// SPDX-License-Identifier: GPL-3.0-only
//! 光标（CAP-2 / EDT-7）：按鼠标位置实时选择形状——
//! 手柄 → 对应方向缩放光标、空格 → 抓手、对象内部 → 十字（要画新标注）、
//! `Ctrl` + 可复制对象 → 复制光标（ADR 0062）、`Ctrl` + 水印 / 不按 Ctrl 拖框边 → 四向移动。
//! 判定直接复用 `pick::pick_target`，保证「看到的光标 = 按下会发生的事」（ADR 0023）。
//! 自绘形状（十字 / 抓手 / 复制）见 `paint` / `copy`，方向与移动光标用系统内置。

mod copy;
mod paint;
mod radius;
mod rotate;

use paint::cross_cursor;

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, HCURSOR, IDC_ARROW, IDC_CROSS, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE,
    LoadCursorW, SetCursor,
};
use windows::core::PCWSTR;

use super::objedit::ObjHandle;
use super::pick::{Handle, PickTarget};
use super::ui::Ui;
use super::wndproc::space_down;

/// 光标画布基准边长（100% DPI）：各形状按 `ui.px(CANVAS_BASE)` 等比缩放。
pub(super) const CANVAS_BASE: f32 = 32.0;

/// 光标形状：箭头（工具栏）、十字（默认）、抓手（空格移动选区）、复制（Ctrl 悬停可复制对象）、
/// 移动与四个方向缩放。
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Shape {
    /// 系统箭头：覆盖层工具栏上（按钮是点击目标，不是绘制区）。
    Arrow,
    Cross,
    Hand,
    /// 复制即将发生（Ctrl + 可复制对象）：自绘箭头 + 加号光标（ADR 0062）。
    Copy,
    /// 四向移动（对象本体、曲线控制柄、选区移动）。
    Move,
    NS,
    WE,
    NWSE,
    NESW,
    /// 圆角控制柄（EDT-1）：自绘圆弧光标，Win32 没有内置对应形状。
    Radius,
    /// 旋转手柄（EDT-23）：自绘弯曲双头箭头光标；给四向移动光标会让人以为是在平移。
    Rotate,
}

impl Shape {
    fn cursor(self, ui: Ui) -> HCURSOR {
        match self {
            Shape::Arrow => load(IDC_ARROW),
            Shape::Cross => cross_cursor(ui),
            Shape::Hand => paint::hand_cursor(ui),
            Shape::Copy => copy::copy_cursor(ui),
            Shape::Move => load(IDC_SIZEALL),
            Shape::NS => load(IDC_SIZENS),
            Shape::WE => load(IDC_SIZEWE),
            Shape::NWSE => load(IDC_SIZENWSE),
            Shape::NESW => load(IDC_SIZENESW),
            Shape::Radius => radius::radius_cursor(ui),
            Shape::Rotate => rotate::rotate_cursor(ui),
        }
    }
}

/// 系统光标句柄（进程共享，`LoadCursorW` 只是查表，无需额外缓存）。
fn load(id: PCWSTR) -> HCURSOR {
    unsafe { LoadCursorW(None, id).unwrap_or_default() }
}

/// 窗口类默认光标（系统十字）：真正的光标由 `WM_SETCURSOR` 主动 `SetCursor`，
/// 这里只做兜底——窗口类不持有会随 DPI 重建的自绘光标句柄（CAP-5）。
pub(in crate::overlay) fn class_cursor() -> HCURSOR {
    load(IDC_CROSS)
}

/// 选区手柄 → 光标形状。
fn sel_shape(h: Handle) -> Shape {
    match h {
        Handle::N | Handle::S => Shape::NS,
        Handle::E | Handle::W => Shape::WE,
        Handle::NW | Handle::SE => Shape::NWSE,
        Handle::NE | Handle::SW => Shape::NESW,
        Handle::Move => Shape::Move,
    }
}

/// 对象手柄 → 光标形状。
fn obj_shape(h: ObjHandle) -> Shape {
    match h {
        ObjHandle::N | ObjHandle::S => Shape::NS,
        ObjHandle::E | ObjHandle::W => Shape::WE,
        ObjHandle::NW | ObjHandle::SE => Shape::NWSE,
        ObjHandle::NE | ObjHandle::SW => Shape::NESW,
        // 箭头端点：拖动即拉长 / 改向；直线端点同理；圆角控制柄：自绘圆弧光标
        ObjHandle::ArrowFrom | ObjHandle::ArrowTo | ObjHandle::LineFrom | ObjHandle::LineTo | ObjHandle::Move => {
            Shape::Move
        }
        ObjHandle::Radius => Shape::Radius,
        // EDT-23：旋转手柄给专门的旋转光标（与画布上的手柄图形同源）
        ObjHandle::Rotate => Shape::Rotate,
    }
}

impl super::Overlay {
    /// 按鼠标位置设置光标。
    pub(super) fn apply_cursor_at(&self, x: i32, y: i32) {
        unsafe {
            let _ = SetCursor(Some(self.cursor_at(x, y).cursor(self.ui)));
        }
    }

    /// 按当前鼠标屏幕位置刷新光标（`WM_SETCURSOR`、空格按下/松开时用）。
    pub(super) fn apply_cursor_now(&self, hwnd: HWND) {
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
            let _ = ScreenToClient(hwnd, &mut p);
        }
        self.apply_cursor_at(p.x, p.y);
    }

    /// 当前位置的光标形状。直接复用 `interaction::on_lbutton_down` 的命中判定
    /// （`pick::pick_target`），保证「看到的光标 = 按下会发生的事」（ADR 0023）。
    pub(super) fn cursor_at(&self, x: i32, y: i32) -> Shape {
        // 拖动中：沿用按下时对应的形状，不因鼠标暂时离开手柄而变回十字
        if let Some(d) = &self.obj_drag {
            return obj_shape(d.handle);
        }
        if self.ctrl_drag.is_some() {
            return Shape::Move;
        }
        if let Some(d) = &self.drag {
            return sel_shape(d.handle);
        }
        if self.draft.is_some() {
            return Shape::Cross;
        }
        // 工具栏与弹出面板（字体列表 / 取色 / 线型 / 徽标形态）是点击目标而非绘制区：鼠标在其上时用系统箭头
        if self.over_font_list(x, y)
            || self.over_color_panel(x, y)
            || self.over_line_menu(x, y)
            || self.over_badge_menu(x, y)
        {
            return Shape::Arrow;
        }
        // 水印滑杆拖动中同样保持箭头（拖出工具栏也不闪回十字）
        if self.water_drag.is_some() {
            return Shape::Arrow;
        }
        // 取色拖动中即使移出面板也保持箭头，避免拖出边界时闪回十字
        if self.color_panel.as_ref().is_some_and(|p| p.dragging()) {
            return Shape::Arrow;
        }
        if let Some(bar) = &self.bar
            && super::geometry::in_rect(bar.rect, x, y)
        {
            return Shape::Arrow;
        }
        // 空格按住时抓手优先：此时鼠标在哪都能拖选区（cursor_at 先跳过工具栏判定）
        if space_down() {
            return Shape::Hand;
        }
        match self.pick_target(x, y, super::wndproc::ctrl_down()) {
            PickTarget::ObjHandle(_, h) => obj_shape(h),
            // 曲线控制柄：拖动改变弯曲程度，用四向移动光标
            PickTarget::CurveCtrl(_) => Shape::Move,
            PickTarget::SelHandle(h) => sel_shape(h),
            PickTarget::ObjCopy(_) => Shape::Copy,
            PickTarget::MoveSelection | PickTarget::ObjBody(_) => Shape::Move,
            // 对象内部与空白都走绘制通道：十字才是诚实的（ADR 0023 §5）
            PickTarget::Inside(_) | PickTarget::InsideEmpty | PickTarget::None => Shape::Cross,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 手柄 → 光标形状映射（光标必须与按下左键会发生的事一致）。
    #[test]
    fn handle_shapes_map_to_directions() {
        for (h, s) in [
            (ObjHandle::N, Shape::NS),
            (ObjHandle::S, Shape::NS),
            (ObjHandle::E, Shape::WE),
            (ObjHandle::W, Shape::WE),
            (ObjHandle::NW, Shape::NWSE),
            (ObjHandle::SE, Shape::NWSE),
            (ObjHandle::NE, Shape::NESW),
            (ObjHandle::SW, Shape::NESW),
            (ObjHandle::Move, Shape::Move),
            (ObjHandle::ArrowFrom, Shape::Move),
            (ObjHandle::ArrowTo, Shape::Move),
            (ObjHandle::LineFrom, Shape::Move),
            (ObjHandle::LineTo, Shape::Move),
            (ObjHandle::Radius, Shape::Radius),
            (ObjHandle::Rotate, Shape::Rotate),
        ] {
            assert_eq!(obj_shape(h), s, "对象手柄 {h:?} 光标映射错误");
        }
        assert_eq!(sel_shape(Handle::N), Shape::NS);
        assert_eq!(sel_shape(Handle::W), Shape::WE);
        assert_eq!(sel_shape(Handle::NW), Shape::NWSE);
        assert_eq!(sel_shape(Handle::SE), Shape::NWSE);
        assert_eq!(sel_shape(Handle::NE), Shape::NESW);
        assert_eq!(sel_shape(Handle::SW), Shape::NESW);
        assert_eq!(sel_shape(Handle::Move), Shape::Move);
    }
}
