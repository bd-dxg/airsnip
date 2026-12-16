// SPDX-License-Identifier: GPL-3.0-only
//! 标题栏矩形并集（CAP-6 二级 / issue #288）：Windows 11 的 `TitleBar` 节点矩形不含左上角的
//! 系统图标（图标是独立子元素，矩形在容器之外），光标停在标题栏拖拽区时下钻就停在它上，
//! 候选左边缘会切在图标右侧。这里把标题栏矩形与直接子元素（图标 + 最小化 / 最大化 / 关闭）
//! 求并集回到完整宽度。
//!
//! **`examples/dom-probe.rs` 用 `#[path]` 直接包含本文件**（bin crate 没有 lib 目标可供 example
//! 引用），改这里两边同时生效——不再靠「两边手动同步」（issue #269 曾因探针与生产逻辑不同步
//! 给出假绿灯）。所以本文件只能依赖 `core`，不依赖 `super::*` 或 `windows` 类型。

/// `TitleBar` 的 ControlType 原始值（`UIA_TitleBarControlTypeId` = 50037）。
pub const TITLEBAR_CONTROL_TYPE: i32 = 50037;

/// 标题栏节点的完整矩形：与直接子元素矩形（裁到窗口边框内）求并集（纯函数，issue #288）。
/// `base` 始终包含在内；子元素只在扩出左 / 右 / 下边界时生效——**上边界固定取 `base.1`**，
/// 不允许被子元素往上拉（标题栏上边就是窗口顶边；若有子元素矩形在更上方，视为异常数据丢弃）。
pub fn titlebar_union(
    base: (i32, i32, i32, i32),
    kids: impl Iterator<Item = (i32, i32, i32, i32)>,
    frame: (i32, i32, i32, i32),
) -> (i32, i32, i32, i32) {
    let mut x0 = base.0;
    let mut x1 = base.0 + base.2;
    let mut y1 = base.1 + base.3;
    for r in kids {
        let Some(c) = clip(r, frame) else { continue };
        x0 = x0.min(c.0);
        x1 = x1.max(c.0 + c.2);
        y1 = y1.max(c.1 + c.3);
    }
    (x0, base.1, x1 - x0, y1 - base.1)
}

/// 矩形裁剪（半开区间）：与 `uia::geom::clip` 同语义，这里内联一份是为了本文件不依赖 `super`。
fn clip(r: (i32, i32, i32, i32), f: (i32, i32, i32, i32)) -> Option<(i32, i32, i32, i32)> {
    let x0 = r.0.max(f.0);
    let y0 = r.1.max(f.1);
    let x1 = (r.0 + r.2).min(f.0 + f.2);
    let y1 = (r.1 + r.3).min(f.1 + f.3);
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 标题栏并集（issue #288）：Win11 标题栏矩形的左缘在系统图标右侧，图标是独立子元素、
    /// 矩形在容器之外；与子元素求并集后左缘应回到窗口左缘，上缘保持不动。
    /// 真实值来自 `dom-probe` 实测（窗口框 586x393@307,200，标题栏 568x28@324,203，
    /// 系统图标 22x22@308,208，三个按钮在右侧）。
    #[test]
    fn titlebar_union_covers_icon_and_stays_inside_frame() {
        let frame = (307, 200, 586, 393);
        let bar = (324, 203, 568, 28);
        let icon = (308, 208, 22, 22);
        let min_btn = (753, 201, 47, 30);
        let got = titlebar_union(bar, [icon, min_btn].into_iter(), frame);
        // 左缘从 324 回到图标的 308；右缘仍为 892（按钮在栏内不扩）；下缘 231（按钮下缘同）
        assert_eq!(got, (308, 203, 584, 28), "应含图标左缘、不越窗口右边框、上缘不动");
        // 子元素超出窗口边框的部分被裁掉（不把候选拉出窗口）
        let outside = (200, 208, 22, 22);
        let got = titlebar_union(bar, [outside].into_iter(), frame);
        assert_eq!(got, bar, "越出窗口边框的矩形不能把标题栏拉宽");
        // 没有子元素时原样返回
        assert_eq!(titlebar_union(bar, [].into_iter(), frame), bar);
    }
}
