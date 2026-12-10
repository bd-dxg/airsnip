// SPDX-License-Identifier: GPL-3.0-only
//! 草稿单测：手绘增量脏区。

use super::update::segment_region;
use crate::editor::Point;

/// 手绘增量脏区（EDT-15）：只覆盖新采样段 + 半个线宽，不覆盖整笔历史，
/// 否则长笔画每帧都要回贴 + 重绘整个笔画包围盒（4K 选区下等于每帧全屏重绘）。
#[test]
fn freehand_dirty_region_covers_only_new_segment() {
    let (a, b) = (Point::new(100.0, 100.0), Point::new(110.0, 100.0));
    let r = segment_region(a, b, 4.0);
    // 段两端 + 半个线宽（2px）都要落在脏区内，否则笔画会被截断
    assert!(r.x <= 98 && r.x + r.w >= 113, "应覆盖整段含端帽：{r:?}");
    assert!(r.y <= 98 && r.y + r.h >= 103, "纵向应覆盖线宽：{r:?}");
    assert!(r.w <= 20 && r.h <= 10, "脏区不应扩到整笔包围盒：{r:?}");

    // 与整笔包围盒对比：长笔画的脏区面积必须远小于整笔
    let whole = segment_region(Point::new(0.0, 0.0), Point::new(1000.0, 800.0), 4.0);
    assert!(r.w * r.h * 100 < whole.w * whole.h, "增量脏区应远小于整笔包围盒");
}
