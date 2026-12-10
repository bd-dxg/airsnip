// SPDX-License-Identifier: GPL-3.0-only
//! 控件悬浮提示（EDT-10）：鼠标悬停工具栏按钮或圆角控制柄约 400ms 后，
//! 在其外侧弹出小气泡显示「名称 · 快捷键」；悬停立即给按钮底色，按下鼠标即隐藏。
//! 色块显示「#RRGGBB · 双击改色」（第一段色值、第二段操作方式，issue #122 / #123）。
//! 决策与取舍（不加开关、一次性定时器）见 `docs/adr/0020-control-tooltips.md`。
//!
//! 分工：本文件状态与命中、`text` 文案表、`paint` 气泡几何与绘制、`tests` 单测。

mod paint;
mod text;

#[cfg(test)]
mod tests;

pub(crate) use paint::{bubble_rect, draw};
pub(crate) use text::{action_label, color_tip_text, compose, gradient_tip_text, hintable};

use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use crate::i18n::OverlayKey as O;
use crate::overlay::Overlay;
use crate::overlay::geometry::{SelRect, expand_rect, union_rect};
use crate::overlay::objedit;
use crate::overlay::pick::pick_radius;
use crate::settings::{UNBOUND, hotkey::vk_name};

use super::Action;

/// 提示延迟（毫秒）。一次性定时器，只在悬停目标变化时重设（ADR 0020）。
pub(crate) const DELAY_MS: u32 = 400;
/// 定时器 ID（覆盖层窗口内唯一，与长截图执行窗口的定时器互不相干）。
pub(crate) const TIMER_ID: usize = 2;

/// 悬停命中（决定按钮底色与气泡目标）。
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Hit {
    /// 工具栏按钮。
    Button(Action),
    /// 圆角控制柄（拖拽型手柄，不加底色）。
    Radius,
}

/// 已弹出的气泡：矩形 + 文字。
pub(crate) struct Bubble {
    pub(crate) rect: SelRect,
    pub(crate) text: String,
}

impl Bubble {
    /// 构造气泡。长截图状态条复用同一套几何与绘制（`longshot::tip`），
    /// 只有它需要从模块外构造。
    pub(crate) fn new(rect: SelRect, text: String) -> Self {
        Self { rect, text }
    }
}

/// 悬浮提示状态（默认无）。
#[derive(Default)]
pub(crate) struct Tip {
    /// 当前悬停目标。
    hover: Option<Hit>,
    /// 已弹出的气泡（延迟到时才有；悬停变化或按下鼠标即清空）。
    pub(crate) bubble: Option<Bubble>,
}

impl Tip {
    /// 悬停的按钮（供工具栏绘制底色）；手柄不参与底色。
    pub(crate) fn hover_button(&self) -> Option<Action> {
        match self.hover {
            Some(Hit::Button(a)) => Some(a),
            _ => None,
        }
    }
}

impl Overlay {
    /// 鼠标移动（EDT-10）：更新悬停目标；变化时重设一次性定时器并撤掉旧气泡。
    pub(in crate::overlay) fn on_tip_hover(&mut self, x: i32, y: i32) {
        // 拖拽 / 绘制中不提示：按下鼠标已隐藏一次，这里兜住按住之后的移动
        if self.dragging() {
            self.hide_tip();
            return;
        }
        let hit = self.tip_target(x, y);
        if hit == self.tip.hover {
            return; // 同一目标内移动不重置计时，避免定时器抖动（ADR 0020）
        }
        let old_hover = self.hover_rect(self.tip.hover);
        self.tip.hover = hit;
        let old_bubble = self.tip.bubble.take().map(|b| b.rect);
        unsafe {
            if hit.is_some() {
                // 同 ID 再次 SetTimer 会替换旧定时器（MSDN），无需先 Kill
                let _ = SetTimer(Some(self.hwnd), TIMER_ID, DELAY_MS, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_ID);
            }
        }
        self.repaint_tip(old_bubble, old_hover);
    }

    /// 悬停延迟到时（EDT-10）：一次性定时器先 Kill，再按当前悬停目标弹气泡。
    pub(in crate::overlay) fn on_tip_timer(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_ID);
        }
        let Some(hit) = self.tip.hover else {
            return;
        };
        let Some(text) = self.tip_text(hit) else {
            return;
        };
        let Some((anchor, vertical)) = self.tip_anchor(hit) else {
            return;
        };
        let (vw, vh) = (self.display.width() as i32, self.display.height() as i32);
        let rect = bubble_rect(anchor, vertical, &text, vw, vh, self.ui);
        self.tip.bubble = Some(Bubble { rect, text });
        self.repaint(expand_rect(rect, 2));
    }

    /// 气泡的锚点（水平对齐）与垂直参照（贴它的外缘）。
    fn tip_anchor(&self, hit: Hit) -> Option<(SelRect, SelRect)> {
        match hit {
            // 按钮：水平对齐按钮，垂直贴整条工具栏外缘（避开第二行）
            Hit::Button(action) => {
                let bar = self.bar.as_ref()?;
                let r = bar.hits.iter().find(|(_, a)| *a == action).map(|(r, _)| *r)?;
                Some((r, bar.rect))
            }
            // 圆角控制柄：没有工具栏，两个方向都贴手柄自身
            Hit::Radius => {
                let obj = self.selected_object()?;
                let (hx, hy) = objedit::radius_handle_point(obj, self.ui)?;
                let pick = pick_radius(self.ui);
                let r = SelRect {
                    x: hx as i32 - pick,
                    y: hy as i32 - pick,
                    w: pick * 2,
                    h: pick * 2,
                };
                Some((r, r))
            }
        }
    }

    /// 隐藏提示（鼠标按下 / 取消，EDT-10）。
    pub(in crate::overlay) fn hide_tip(&mut self) {
        let old_hover = self.hover_rect(self.tip.hover);
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_ID);
        }
        let old_bubble = self.tip.bubble.take().map(|b| b.rect);
        self.tip.hover = None;
        if old_hover.is_none() && old_bubble.is_none() {
            return;
        }
        self.repaint_tip(old_bubble, old_hover);
    }

    /// 工具栏重建（选区变化 / 第二行显隐）：作废悬停目标与气泡，返回旧气泡矩形。
    /// 不自行重绘：调用方本就要重画工具栏与选区装饰，只需夹住旧气泡区域。
    pub(in crate::overlay) fn reset_tip(&mut self) -> Option<SelRect> {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_ID);
        }
        self.tip.hover = None;
        self.tip.bubble.take().map(|b| b.rect)
    }

    /// 气泡文案：「名称 · 快捷键」；不提示的控件返回 None。色块显示色值 + 双击改色。
    fn tip_text(&self, hit: Hit) -> Option<String> {
        match hit {
            // 色块：纯色显示色值 + 双击改色，渐变色块显示起止色 + 双击换一套（issue #122 / #123，EDT-19）
            Hit::Button(Action::Color(i)) if i >= crate::editor::GRADIENT_SWATCH => {
                Some(gradient_tip_text(&self.gradient))
            }
            Hit::Button(Action::Color(i)) => Some(color_tip_text(self.colors[i])),
            Hit::Button(a) => Some(compose(action_label(a)?.text(), self.key_suffix(a).as_deref())),
            // 圆角控制柄（EDT-1/ADR 0010）没有快捷键
            Hit::Radius => Some(O::TipRadius.text().into()),
        }
    }

    /// 按钮的快捷键后缀；无快捷键或已被清空（`UNBOUND`）时返回 None。
    fn key_suffix(&self, action: Action) -> Option<String> {
        let vk = match action {
            Action::Move => self.tool_keys.move_key,
            Action::Tool(crate::editor::Tool::Rect) => self.tool_keys.rect,
            Action::Tool(crate::editor::Tool::Arrow) => self.tool_keys.arrow,
            Action::Tool(crate::editor::Tool::Text) => self.tool_keys.text,
            Action::Tool(crate::editor::Tool::Blur) => self.tool_keys.blur,
            Action::Tool(crate::editor::Tool::Highlight) => self.tool_keys.highlight,
            Action::Tool(crate::editor::Tool::Glow) => self.tool_keys.glow,
            Action::Tool(crate::editor::Tool::Number) => self.tool_keys.number,
            Action::Tool(crate::editor::Tool::Line) => self.tool_keys.line,
            Action::Tool(crate::editor::Tool::Ellipse) => self.tool_keys.ellipse,
            Action::Tool(crate::editor::Tool::Freehand) => self.tool_keys.freehand,
            // EDT-23：水印用字母 W（数字键已用完）
            Action::Tool(crate::editor::Tool::Watermark) => self.tool_keys.watermark,
            Action::Longshot => self.longshot_key,
            Action::Pin => self.pin_key,
            // 硬编码快捷键：与 `wndproc` 的按键分支保持一致
            Action::Undo => return Some("Ctrl+Z".into()),
            Action::Redo => return Some("Ctrl+Y".into()),
            Action::Copy => return Some("Ctrl+C".into()),
            // 保存 / 快速保存的键已可配（ADR 0041）：提示必须读配置，
            // 写死的 `Ctrl+S` 在用户改键后就是谎报。`UNBOUND` 时不出后缀。
            Action::Save => return text::combo_key_name(self.quick.save_key, self.quick.save_modifiers),
            Action::QuickSave => return text::combo_key_name(self.quick.key, self.quick.modifiers),
            _ => return None,
        };
        (vk != UNBOUND).then(|| vk_name(vk))
    }

    /// 鼠标位置的提示目标：工具栏按钮优先，其次圆角控制柄。
    fn tip_target(&self, x: i32, y: i32) -> Option<Hit> {
        if let Some(bar) = self.bar.as_ref()
            && let Some(a) = bar.hit(x, y)
        {
            // 命中工具栏即定案：第二行控件返回 None（不提示）
            return hintable(a).then(|| Hit::Button(a));
        }
        let obj = self.selected_object()?;
        let (hx, hy) = objedit::radius_handle_point(obj, self.ui)?;
        let pick = pick_radius(self.ui) as f32;
        ((hx - x as f32).abs() <= pick && (hy - y as f32).abs() <= pick).then_some(Hit::Radius)
    }

    /// 是否正在拖拽 / 绘制（此期间不提示）。
    /// 水印滑杆也算：拖着轨道超过 400ms 会冒出一个提示气泡，遮住正在调的数值。
    fn dragging(&self) -> bool {
        self.drag.is_some()
            || self.draft.is_some()
            || self.obj_drag.is_some()
            || self.ctrl_drag.is_some()
            || self.water_drag.is_some()
    }

    /// 重绘提示相关区域：悬停按钮（底色变化）与旧气泡矩形。
    /// 只重绘按钮而非整条工具栏：鼠标扫过一排按钮时，每次重绘整条会平白多出几十倍像素量。
    fn repaint_tip(&mut self, old_bubble: Option<SelRect>, old_hover: Option<SelRect>) {
        let new_hover = self.hover_rect(self.tip.hover);
        let dirty = union_rect(
            union_rect(
                old_hover.map(|r| expand_rect(r, 1)),
                new_hover.map(|r| expand_rect(r, 1)),
            ),
            old_bubble.map(|r| expand_rect(r, 2)),
        );
        if let Some(r) = dirty {
            self.repaint(r);
        }
    }

    /// 悬停目标的按钮矩形（脏区用）；手柄与无命中返回 None。
    fn hover_rect(&self, hit: Option<Hit>) -> Option<SelRect> {
        let Hit::Button(action) = hit? else {
            return None;
        };
        self.bar
            .as_ref()?
            .hits
            .iter()
            .find(|(_, a)| *a == action)
            .map(|(r, _)| *r)
    }
}
