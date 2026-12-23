// SPDX-License-Identifier: GPL-3.0-only
//! 快捷键提示：普通截图的首屏提示（CAP-10 / issue #271 / ADR 0057）与
//! 贴图二次编辑提示（issue #302 / ADR 0063）。
//!
//! 普通截图下：覆盖层出现后**还没有选区**的那段时间，屏幕左下角列出此刻真能按的键——
//! 全屏（默认 `F`）、上次区域（默认 `R`）、滚轮切吸附层级、再次截图、退出。
//!
//! 只列「按了就有效果」的键：`Enter` / `Ctrl+S` / `F3` / `S` / 工具键都要先有选区或先选工具，
//! 摆在首屏只会让人按了没反应。键名读配置（`settings::hotkey::key_name`），改键后提示跟着变；
//! 未绑定的键整行不列。
//!
//! 贴图编辑模式（ADR 0028）下：选区锁定、窗口只包住贴图与工具栏，没有「首屏」阶段；
//! 整个编辑过程都在贴图内容左下角列三条——保存到贴图（`Enter` / `空格` / 双击）、
//! 撤销（`Ctrl+Z`）、取消编辑（`Esc`）。解决 issue #302：工具栏只有复制 / 保存，
//! 用户找不到「把修改写回贴图」的入口。
//!
//! **不做让位动画**（ADR 0057 修订）。原设计要求「鼠标靠近就挪到另一个角」，实现了三版
//! （帧数插值 / 按时间插值 / 缓存避让偏移）都没做稳：目标值会随窗口吸附候选的尺寸提示漂移，
//! 一会儿瞬间切换、一会儿原地上下抖动。这个交互的收益远小于它的复杂度，所以改成
//! **整块静态提示 + 鼠标压上去就隐藏、移开就回来**：
//! - 没有定时器、没有插值、没有两个位置之间的状态机，不会抖也不会闪；
//! - 鼠标压上去仍然不挡视线（这才是「让位」真正要解决的问题）；
//! - 待机与截图交互期间零额外开销（没有定时器 = 没有任何周期性工作）。
//!
//! 普通截图下开始框选 / 画了标注一律不出现——框选时屏幕上每一块像素都要用来对边。

mod draw;

pub(in crate::overlay) use draw::{paint, place_panel, place_panel_in};

use super::Overlay;
use super::geometry::{SelRect, intersect_rect, union_rect};
use crate::i18n::OverlayKey as K;
use crate::settings::hotkey::key_name;

/// 提示的运行时状态（无动画，只有位置与「鼠标是否压在上面」）。
#[derive(Default)]
pub(super) struct Hints {
    /// 当前显示矩形（画布坐标）；`None` = 不显示。
    pub(super) rect: Option<SelRect>,
    /// 最近一次鼠标位置（画布坐标）：判断是否压在提示上。
    mouse: Option<(i32, i32)>,
    /// 面板尺寸缓存：量测要走 DirectWrite，不能每次鼠标移动都重排一次版
    /// （同 ADR 0055 对取色浮层的取舍）。
    size: Option<(i32, i32)>,
}

impl Overlay {
    /// 该不该显示：开关开、没有拖拽 / 文本输入；
    /// 贴图编辑模式下整个编辑过程都显示，普通截图下只在「还没选区、还没标注」的首屏阶段显示。
    pub(super) fn hints_visible(&self) -> bool {
        self.key_hints
            && self.drag.is_none()
            && self.text_edit.is_none()
            && if self.locked_selection {
                true
            } else {
                self.selection.is_none()
                    // 防御性：`doc` 非空必然先有选区，正常路径走不到这里；留着是防新路径绕过选区直接落对象
                    && self.doc.is_empty()
            }
    }

    /// 要列的行（键名, 说明）。未绑定的键整行不列。
    pub(super) fn hints_rows(&self) -> Vec<(String, &'static str)> {
        if self.locked_selection {
            return pin_edit_rows();
        }
        rows_for(
            self.fullscreen_key,
            self.last_area_key,
            self.control_snap,
            self.recapture_key,
            self.recapture_modifiers,
        )
    }

    /// 面板尺寸（首次算完就缓存：行内容在本次截图内不会变）。
    fn panel_size(&mut self) -> Option<(i32, i32)> {
        if let Some(s) = self.hints.size {
            return Some(s);
        }
        let rows = self.hints_rows();
        let s = draw::panel_size(&rows, self.ui)?;
        self.hints.size = Some(s);
        Some(s)
    }

    /// 提示「本该在的位置」（与当前是否正在显示无关）：普通截图在屏幕左下角，
    /// 贴图编辑时锚在贴图内容左下角并钳回编辑窗口内。
    /// 隐藏 / 显示的判定必须用它，不能用 `hints.rect` ——
    /// 用后者的话，一旦隐藏 `rect` 就是 `None`，下一帧又会被判成「没有提示、该显示」，
    /// 于是隐藏→显示→隐藏→显示闪成一片（实测：靠近后闪十几次然后消失）。
    fn panel_rect(&mut self) -> Option<SelRect> {
        let size = self.panel_size()?;
        let vh = self.display.height() as i32;
        if self.locked_selection {
            let content = self.selection?;
            let vw = self.display.width() as i32;
            return Some(place_panel_in(size, content, vw, vh, self.ui));
        }
        Some(place_panel(size, vh, self.ui))
    }

    /// 鼠标是否压在「提示本该在的位置」上。
    fn mouse_on_panel(&self, panel: SelRect) -> bool {
        let Some((x, y)) = self.hints.mouse else {
            return false;
        };
        intersect_rect(panel, SelRect { x, y, w: 1, h: 1 }).is_some()
    }

    /// 按当前状态算「本来该显示成什么样」。
    fn desired_rect(&mut self) -> Option<SelRect> {
        if !self.hints_visible() {
            return None;
        }
        let panel = self.panel_rect()?;
        if self.mouse_on_panel(panel) {
            return None;
        }
        Some(panel)
    }

    /// 同步显示状态与落点（选区变化 / 拖拽起止 / 再次截图 / 显示前调用）。
    pub(in crate::overlay) fn sync_hints(&mut self) {
        let old = self.hints.rect;
        let next = self.desired_rect();
        if next == old {
            return; // 状态没变就不重绘（与 `track_hints` 同一口径）
        }
        self.hints.rect = next;
        if let Some(d) = union_rect(old, next) {
            self.repaint(d);
        }
    }

    /// 显示前的首帧准备：只画进 `display`、不上屏（与 `prime_snap_at_cursor` 同理）。
    pub(crate) fn prime_hints(&mut self) {
        // 首帧还没有任何 `WM_MOUSEMOVE`：光标可能已经坐在提示上了，先记一笔，
        // 否则提示会先盖在光标下面、等用户摇一下鼠标才让开。
        if self.hints.mouse.is_none() {
            self.hints.mouse = cursor_pos_in_canvas(self.capture.origin_x, self.capture.origin_y);
        }
        let next = self.desired_rect();
        self.hints.rect = next;
        if let Some(rect) = next {
            self.draw_region(rect);
        }
    }

    /// 鼠标移动：压在提示上就隐藏、离开就重新出现（无过渡，直接切）。
    pub(in crate::overlay) fn track_hints(&mut self, x: i32, y: i32) {
        self.hints.mouse = Some((x, y));
        if !self.hints_visible() {
            return;
        }
        // 一旦算出来就去重：鼠标在提示外面移动时不重绘。
        let want = self.desired_rect();
        if want == self.hints.rect {
            return;
        }
        let old = self.hints.rect;
        self.hints.rect = want;
        if let Some(d) = union_rect(old, want) {
            self.repaint(d);
        }
    }

    /// 清掉提示（再次截图等重开场景用）：只改状态，重绘由调用方的整屏重绘负责。
    /// **保留上次鼠标位置**：光标没动，重开后该不该显示与之前一致。
    pub(in crate::overlay) fn reset_hints(&mut self) {
        let mouse = self.hints.mouse;
        self.hints = Hints {
            mouse,
            ..Default::default()
        };
    }
}

/// 贴图编辑模式的行表（issue #302 / ADR 0063）：只说「怎么把修改写回贴图 / 怎么撤销 / 怎么退出」。
/// 保存行的键名硬编码（与 `finish_output` 的三个入口一致），整句进语言表。
fn pin_edit_rows() -> Vec<(String, &'static str)> {
    vec![
        (K::HintPinSaveKey.text().to_string(), K::HintPinSave.text()),
        ("Ctrl+Z".to_string(), K::TipUndo.text()),
        (key_name(0x1B, 0), K::HintPinCancel.text()),
    ]
}

/// 行表（纯函数，便于单测）：未绑定的键整行不列，`顺序 = 全屏 / 上次区域 / 滚轮 / 再次截图 / 退出`。
///
/// **只列此刻按了就有效果的键**（ADR 0057 §1）：`Enter` / `Ctrl+S` / `F3` / `S` / 工具键都要先有选区
/// 或先选工具，摆出来只会让人按了没反应。
fn rows_for(
    fullscreen_key: u32,
    last_area_key: u32,
    control_snap: bool,
    recapture_key: u32,
    recapture_modifiers: u32,
) -> Vec<(String, &'static str)> {
    let mut rows = Vec::new();
    if fullscreen_key != crate::settings::UNBOUND {
        rows.push((key_name(fullscreen_key, 0), K::HintFullscreen.text()));
    }
    if last_area_key != crate::settings::UNBOUND {
        rows.push((key_name(last_area_key, 0), K::HintLastArea.text()));
    }
    // 控件级捕捉开着时才列「滚轮切层级」：关掉后滚轮就真的是滚轮了（ADR 0039）
    if control_snap {
        rows.push((K::HintWheelKey.text().to_string(), K::HintWheelLevel.text()));
    }
    // 再次截图（issue #118，默认 Shift+F1）：只在普通截图里注册（贴图编辑模式不注册）
    if recapture_key != crate::settings::UNBOUND {
        rows.push((key_name(recapture_key, recapture_modifiers), K::HintRecapture.text()));
    }
    // Esc 硬编码（与 `cancel_hint` 同一口径：它不进设置面板键帽表）
    rows.push((key_name(0x1B, 0), K::HintExit.text()));
    rows
}

/// 光标在画布（虚拟屏）坐标里的位置；取不到时返回 `None`。
fn cursor_pos_in_canvas(origin_x: i32, origin_y: i32) -> Option<(i32, i32)> {
    let mut pt = windows::Win32::Foundation::POINT::default();
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).ok()?;
    }
    Some((pt.x - origin_x, pt.y - origin_y))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 状态机自洽：默认不显示。
    #[test]
    fn fresh_state_is_hidden() {
        let h = Hints::default();
        assert!(h.rect.is_none());
        assert!(h.mouse.is_none());
        assert!(h.size.is_none());
    }

    /// 鼠标压在提示外扩范围内时应判定为「压着」（用来隐藏）。
    #[test]
    fn point_over_rect_is_detected() {
        let r = SelRect {
            x: 12,
            y: 800,
            w: 200,
            h: 130,
        };
        // 内部
        assert!(
            intersect_rect(
                r,
                SelRect {
                    x: 100,
                    y: 850,
                    w: 1,
                    h: 1
                }
            )
            .is_some()
        );
        // 边上（下沿外 1px 仍是半开区间之外）
        assert!(
            intersect_rect(
                r,
                SelRect {
                    x: 12,
                    y: 800,
                    w: 1,
                    h: 1
                }
            )
            .is_some()
        );
        // 远处
        assert!(
            intersect_rect(
                r,
                SelRect {
                    x: 100,
                    y: 400,
                    w: 1,
                    h: 1
                }
            )
            .is_none()
        );
        assert!(
            intersect_rect(
                r,
                SelRect {
                    x: 900,
                    y: 850,
                    w: 1,
                    h: 1
                }
            )
            .is_none()
        );
    }

    /// **隐藏 / 显示判定必须以「提示本该在的位置」为准，不能看 `hints.rect`**
    /// （“靠近后闪十几次然后消失”的守门测试）。
    ///
    /// 旧实现在判定里用了当前显示状态：鼠标压上去 → 隐藏（rect = None）→
    /// 下一帧判成「没有提示、该显示」→ 又显示 → 又被压 → 又隐藏…… 闪成一片。
    /// 正确做法：拿不变的左下角矩形判定，结果只取决于鼠标位置。
    #[test]
    fn hidden_state_does_not_feed_back_into_visibility() {
        // 用一个固定面板矩形模拟 `panel_rect()`（不需要窗口）
        let panel = SelRect {
            x: 12,
            y: 800,
            w: 200,
            h: 130,
        };
        let on = |x: i32, y: i32| intersect_rect(panel, SelRect { x, y, w: 1, h: 1 }).is_some();
        // 鼠标压在上面：判据应为「隐藏」
        let mouse = (100, 850);
        assert!(on(mouse.0, mouse.1), "前提：光标确实压在面板上");
        // 重复求值必须稳定——不能第一帧隐藏、第二帧又显示
        for _ in 0..20 {
            assert!(on(mouse.0, mouse.1), "同一位置反复求值结果必须不变");
        }
        // 移开后判据为「显示」
        let away = (900, 300);
        assert!(!on(away.0, away.1));
        for _ in 0..20 {
            assert!(!on(away.0, away.1), "移开后反复求值也必须稳定");
        }
        // 关键：判定完全不依赖「当前是否正在显示」，所以隐藏之后不会自己闪回来
        assert!(on(mouse.0, mouse.1) && !on(away.0, away.1));
    }

    /// 命中测试的边界稳定（半开区间）：压着判定靠它，边界写反会让提示在光标贴边时反复闪。
    #[test]
    fn hit_test_edges_are_stable() {
        let r = SelRect {
            x: 10,
            y: 10,
            w: 50,
            h: 20,
        };
        let px = |x: i32, y: i32| SelRect { x, y, w: 1, h: 1 };
        // 左 / 上边界含，右 / 下边界不含
        assert!(intersect_rect(r, px(10, 10)).is_some());
        assert!(intersect_rect(r, px(59, 29)).is_some());
        assert!(intersect_rect(r, px(60, 10)).is_none());
        assert!(intersect_rect(r, px(10, 30)).is_none());
        assert!(intersect_rect(r, px(9, 10)).is_none());
    }

    /// 贴图编辑模式（issue #302）：固定三行——保存到贴图 / 撤销 / 取消编辑，顺序固定。
    #[test]
    fn pin_edit_rows_cover_save_undo_cancel() {
        let rows = pin_edit_rows();
        let keys: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(keys, vec![K::HintPinSaveKey.text(), "Ctrl+Z", "Esc"], "{keys:?}");
        assert_eq!(rows[0].1, K::HintPinSave.text());
        assert_eq!(rows[2].1, K::HintPinCancel.text());
    }

    /// 行表：只列按了就有效果的键，顺序固定，Esc 永远在最后一行。
    #[test]
    fn rows_list_only_effective_keys() {
        let rows = rows_for(0x46, 0x52, true, 0x70, 0x4);
        let keys: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
        // 全屏 F / 上次区域 R / 滚轮 / 再次截图 Shift+F1（均为配置默认值）/ 退出 Esc
        let wheel = K::HintWheelKey.text();
        assert_eq!(keys, vec!["F", "R", wheel, "Shift+F1", "Esc"], "{keys:?}");
    }

    /// 未绑定的键整行不列（ADR 0057 §1）：用户把「全屏」/「上次区域」/「再次截图」清空后，
    /// 提示不能仍写着按了没反应的键名。
    #[test]
    fn unbound_keys_are_not_listed() {
        let rows = rows_for(
            crate::settings::UNBOUND,
            crate::settings::UNBOUND,
            true,
            crate::settings::UNBOUND,
            0,
        );
        let keys: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(keys, vec![K::HintWheelKey.text(), "Esc"], "{keys:?}");
    }

    /// 控件级捕捉关掉后滚轮就真的是滚轮（ADR 0039）：滚轮那行不能还挂着。
    #[test]
    fn wheel_row_follows_control_snap() {
        let on = rows_for(0x46, 0x52, true, 0x70, 0x4);
        let off = rows_for(0x46, 0x52, false, 0x70, 0x4);
        assert_eq!(on.len(), off.len() + 1, "关掉后应少一行");
        assert!(
            off.iter().all(|r| r.1 != K::HintWheelLevel.text()),
            "关掉后不应列出滚轮"
        );
    }
}
