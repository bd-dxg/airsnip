// SPDX-License-Identifier: GPL-3.0-only
//! 编辑对象模型（EDT-1/EDT-2/EDT-3/EDT-7，PRD 6.3.3）：
//! 底图保持不变，标注以矢量对象列表叠加；列表顺序即 z 序（越靠后越上层）。
//! 坐标统一为覆盖层坐标系下的物理像素。
//!
//! 分工：`geom` 基础量（点 / 包围盒）、`kind` 对象几何与包围盒、本文件 `Object` 与再导出。

mod corner;
mod curve;
mod document;
mod geom;
mod gradient;
mod hit;
mod kind;
mod linestyle;
mod number;
pub(crate) mod oklab;
pub(crate) mod palette;
mod style;
pub(crate) mod text;
mod tool;
mod transform;
pub(crate) mod water;
mod water_corner;

#[cfg(test)]
mod tests;

pub use curve::{
    SEGMENTS as CURVE_SEGMENTS, dist_to_polyline, end_tangent, flatten, head_entry_t, point_at, polyline_len,
    split_left, t_at_arc_from_end,
};
pub use document::{Document, MAX_HISTORY};
pub use geom::{Bounds, Point, arrow_head_len};
pub use gradient::{Gradient, HUE_SPAN, HUE_STEP, STOPS as GRADIENT_STOPS};
pub use kind::Kind;
pub use linestyle::{LineStyle, line_store, line_take};
pub use number::{Badge, BadgeMark, badge_store, badge_take, next_number, number_arrow_start};
pub use palette::{
    DEFAULT_COLORS, GRADIENT_SWATCH, SOLID_COUNT, SWATCH_COUNT, color_index_store, color_index_take, colors_store,
    colors_take,
};
pub use style::Style;
pub use tool::{
    DEFAULT_BLUR_RADIUS, DEFAULT_FONT_FAMILY, DEFAULT_FONT_SIZE, DEFAULT_LINE_WIDTH, DEFAULT_NUMBER_FONT_SIZE,
    FONT_SIZE_RANGE, Mode, Tool,
};
pub use transform::{ArrowEnd, scale_factors, snap_direction, square_corner};
pub use water::{ALPHA_RANGE, ALPHA_STEP, DEFAULT_ALPHA, WaterContent, WaterCorner, WaterKind};

/// 一个标注对象。
#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub kind: Kind,
    pub style: Style,
}

impl Object {
    /// 一个标注对象是否命中点 `q`（容差含半个线宽，EDT-3a/EDT-7）。
    pub fn hit(&self, q: Point, tol: f32) -> bool {
        self.kind.hit(q, tol + self.style.width * 0.5)
    }

    pub fn bounds(&self) -> Bounds {
        self.kind.bounds(&self.style)
    }
}
