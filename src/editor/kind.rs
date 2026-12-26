// SPDX-License-Identifier: GPL-3.0-only
//! 标注对象几何（EDT-1/2/3/4/5/6/12/13/14/15/20/23）：`Kind` 定义与它的构造、控制点、
//! 包围盒计算。基础量（`Point` / `Bounds` / `arrow_head_len`）见 `geom`。

use std::sync::Arc;

use crate::editor::curve;
use crate::editor::number;
use crate::editor::text;
use crate::editor::water;

use super::geom::{Bounds, Point, arrow_head_len, lerp};
use super::number::Badge;
use super::style::Style;
use super::water::{WaterContent, WaterCorner};
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// EDT-1 矩形：对角两点；`radius` 圆角半径；`filled` 是否填充（描边始终绘制）。
    Rect {
        a: Point,
        b: Point,
        radius: f32,
        filled: bool,
    },
    /// EDT-2/EDT-3 箭头：尾部 `from` → 尖端 `to`，三次贝塞尔控制点 `c1`/`c2`。
    Arrow {
        from: Point,
        c1: Point,
        c2: Point,
        to: Point,
    },
    /// EDT-4 文本：`pos` 为文字左上角；`text` 为内容（共享字符串，保持对象 Clone）；
    /// `font_size` 字号（物理像素）；`font_family` 字体族名；`bold`/`italic` 粗体与斜体；
    /// `stroke` 自动反色描边（ADR 0066：宽度随字号 8%、圆角向外扩、不参与包围盒与折行）；
    /// `size` 为测量缓存（文字宽高，不含内边距），由渲染层测量后写入。
    Text {
        pos: Point,
        text: std::sync::Arc<str>,
        font_size: f32,
        font_family: std::sync::Arc<str>,
        bold: bool,
        italic: bool,
        stroke: bool,
        /// 自动折行的可用宽度（issue #221）：`None` = 不折行（老行为）。
        /// 创建时按「选区右边界 − 文字起点」定一次（`textinput::commit_text`），
        /// 之后拖选区不重排，双击再编辑提交时按当时选区刷新；缩放对象时跟着横向比例缩。
        wrap: Option<f32>,
        size: (f32, f32),
    },
    /// EDT-6 高亮：对角两点，荧光笔效果（半透明色块 + Multiply 混合，不遮挡文字）；
    /// `corner` 圆角半径（与矩形同一套手柄，0 = 直角）。
    Highlight { a: Point, b: Point, corner: f32 },
    /// EDT-5 高斯模糊：对角两点，`radius` 为模糊**强度**（由滚轮调），
    /// `corner` 为圆角半径（勿混用命名，见 `editor::corner`）。
    Blur {
        a: Point,
        b: Point,
        radius: f32,
        corner: f32,
    },
    /// 高亮（聚光效果，与荧光笔是两种功能）：对角两点 + `corner` 圆角半径。
    /// 选区其余部分暗化、该区域显示原图亮度，详见渲染层说明。
    Glow { a: Point, b: Point, corner: f32 },
    /// EDT-12 序号标记 / EDT-20 徽标：`center` 为徽标圆心（按下点），`tip` 为引线箭头尖端
    /// （拖动终点）；`mark` 为徽标内容（编号 / 对勾 / 叉号），`font_size` 为内容字号（滚轮连续调）。
    /// `radius` 为徽标圆半径：由渲染层按字号与内容测量后写入（与 `Kind::Text::size` 同源约定）。
    Number {
        center: Point,
        tip: Point,
        mark: Badge,
        font_size: f32,
        radius: f32,
    },
    /// EDT-13 直线：无箭头的纯线段，`from` → `to` 两端点。
    /// Shift 绘制约束为水平 / 垂直 / 45°（见 `transform::snap_direction`）。
    Line { from: Point, to: Point },
    /// EDT-14 椭圆：外接矩形对角两点 `a`/`b`；`filled` 是否填充（与矩形同套路，
    /// Shift 绘制约束为正方形外接矩形 → 正圆，见 `transform::square_corner`）。
    Ellipse { a: Point, b: Point, filled: bool },
    /// EDT-15 手绘自由笔画：原始折线点列（拖动时按最小间距采样），
    /// 渲染层用「相邻点中点 + 二次贝塞尔」平滑；命中测试直接按折线距离。
    ///
    /// 点列用 `Arc` 共享：撤销栈是整份对象列表的快照（`Document`），长笔画若独占
    /// 一份点列，100 层历史会让内存随笔画长度线性膨胀。共享后只有被编辑的那一笔深拷贝。
    Freehand { pts: Arc<Vec<Point>> },
    /// EDT-23 水印：`a` / `b` 为**未旋转**的本地对角点，`angle` 绕框中心（弧度），
    /// `alpha` 透明度，`tile` 平铺（固定 45°，忽略 `angle`）；内容见 `WaterContent`。
    /// 框即尺寸：单个水印的文字按框高定字号（超宽自动缩），图片按比例贴合框。
    /// 几何换算与旋转都在本地坐标里做（`editor::water`），只有脏区用旋转后 AABB。
    ///
    /// `tune` 字号系数（默认 1.0）、`gap` 平铺间距系数（默认 1.25）：与透明度一样属于
    /// 「这个水印自己的观感」，存对象上而不是全局常量（滚轮改字号、第二行的两条滑杆改透明度与间距）。
    Watermark {
        a: Point,
        b: Point,
        angle: f32,
        alpha: f32,
        tile: bool,
        /// 字号系数：渲染时乘到「框高定下的字号」上。平铺按行数档位取值，单个按比例步进。
        tune: f32,
        /// 平铺间距系数：相邻内容中心距离 = 内容尺寸 × 它（单个水印不用）。
        gap: f32,
        /// 平铺图案的相位偏移（画布像素，相对框中心；单个恒 `(0,0)`）：
        /// 平铺的框恒等于选区、动不了，所以「移动平铺」改的是它——框不变、阵列起点跟着鼠标走
        /// （用户反馈「平铺只能旋转不能移动位置」）。
        shift: Point,
        content: Arc<WaterContent>,
    },
    /// 自动水印预设贴上的角落水印（issue #313）：位置由选区角落 + 固定比例算出，
    /// 不可拖动 / 旋转 / 缩放 / 调透明度；字号比例用鼠标悬停滚轮调。`a`/`b` 是最终黑底框（画布坐标），
    /// 选区平移 / 缩放时由覆盖层重新算（`render::corner::layout`）。
    CornerWatermark {
        /// 贴在哪一角（选区内边距由图幅短边比例算）。
        corner: WaterCorner,
        /// 黑底圆角矩形的对角点（画布坐标）。
        a: Point,
        b: Point,
        /// 已求值的静态文字（`{datetime}` 已在截图时替换）。
        text: Arc<str>,
        /// 字体族名。
        font_family: Arc<str>,
        /// 已解析字号（画布像素，含过长自动缩小）。
        size: f32,
        /// 字号比例（图幅短边 × 比例）：选区变动重新算时沿用，不随配置漂移。
        font_ratio: f32,
        /// 折行宽度：`None` = 不折行；过长时先缩字号再换行。
        wrap: Option<f32>,
        /// 黑底不透明度 0..=1（文字颜色在 `style.color`）。
        bg_alpha: f32,
    },
}

impl Kind {
    /// 直线箭头：控制点取起点→终点的 1/3、2/3 处（EDT-3 控制柄初始位置）。
    pub fn arrow(from: Point, to: Point) -> Self {
        Kind::Arrow {
            from,
            c1: lerp(from, to, 1.0 / 3.0),
            c2: lerp(from, to, 2.0 / 3.0),
            to,
        }
    }

    /// 两个控制点（非箭头返回 None）。
    pub fn control_points(&self) -> Option<[Point; 2]> {
        match *self {
            Kind::Arrow { c1, c2, .. } => Some([c1, c2]),
            Kind::Rect { .. }
            | Kind::Text { .. }
            | Kind::Highlight { .. }
            | Kind::Blur { .. }
            | Kind::Glow { .. }
            | Kind::Number { .. }
            | Kind::Line { .. }
            | Kind::Ellipse { .. }
            | Kind::Freehand { .. }
            | Kind::Watermark { .. }
            | Kind::CornerWatermark { .. } => None,
        }
    }

    /// 拖动控制柄（EDT-3）；`index` 为 0（尾部侧）或 1（头部侧）。
    pub fn set_control(&mut self, index: usize, p: Point) {
        if let Kind::Arrow { c1, c2, .. } = self {
            match index {
                0 => *c1 = p,
                _ => *c2 = p,
            }
        }
    }

    /// 双击控制柄恢复直线（EDT-3）；返回是否发生变化。
    pub fn reset_curve(&mut self) -> bool {
        let Kind::Arrow { from, to, .. } = self else {
            return false;
        };
        let straight = Kind::arrow(*from, *to);
        if &straight == self {
            return false;
        }
        *self = straight;
        true
    }

    /// 几何包围盒，含线宽一半与箭头头部的余量（供脏区计算使用）。
    pub fn bounds(&self, style: &Style) -> Bounds {
        let half = style.width * 0.5 + 1.0;
        match self {
            Kind::Rect { a, b, .. } => Bounds::around(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y), half),
            Kind::Arrow { from, c1, c2, to } => {
                // 曲线必落在控制点凸包内，故取凸包包围盒（精确上界）再补头部尺寸
                let pad = half.max(arrow_head_len(style.width) * 0.5);
                let (x0, y0, x1, y1) = curve::hull_bounds(*from, *c1, *c2, *to);
                Bounds::around(x0, y0, x1, y1, pad)
            }
            // 区域类（高亮/模糊/聚光）：整块都是绘制内容，外扩 1px 保证脏区取整
            Kind::Highlight { a, b, .. } | Kind::Blur { a, b, .. } | Kind::Glow { a, b, .. } => {
                Bounds::around(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y), 1.0)
            }
            // EDT-12 序号标记：徽标圆与引线箭头的并集（几何见 `number`）
            Kind::Number {
                center, tip, radius, ..
            } => number::bounds(*center, *tip, *radius, style),
            // 文本：范围由测量缓存决定（EDT-4），padding 随字号缩放
            Kind::Text {
                pos, size, font_size, ..
            } => text::bounds(*pos, *size, *font_size),
            // EDT-13 直线：两端点外扩线宽一半（无箭头头部余量）
            Kind::Line { from, to } => Bounds::around(
                from.x.min(to.x),
                from.y.min(to.y),
                from.x.max(to.x),
                from.y.max(to.y),
                half,
            ),
            // EDT-14 椭圆：外接矩形外扩线宽一半
            Kind::Ellipse { a, b, .. } => Bounds::around(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y), half),
            // EDT-23 水印：旋转后的 AABB（脏区 / 绘制裁剪用），内部再外扩 1px。
            // 平铺时框水平（只有内容斜排），见 `water::frame_angle`。
            Kind::Watermark { a, b, angle, tile, .. } => {
                water::rotated_bounds(*a, *b, water::frame_angle(*angle, *tile))
            }
            // 角落水印（issue #313）：黑底框本身即包围盒，外扩 1px
            Kind::CornerWatermark { a, b, .. } => {
                Bounds::around(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y), 1.0)
            }
            // EDT-15 手绘：点列包围盒外扩线宽一半
            Kind::Freehand { pts } => {
                let mut x0 = f32::INFINITY;
                let mut y0 = f32::INFINITY;
                let mut x1 = f32::NEG_INFINITY;
                let mut y1 = f32::NEG_INFINITY;
                for p in pts.iter() {
                    x0 = x0.min(p.x);
                    y0 = y0.min(p.y);
                    x1 = x1.max(p.x);
                    y1 = y1.max(p.y);
                }
                if x1 < x0 || y1 < y0 {
                    // 空点列（不应发生，防退化）：给 1px 兜底
                    Bounds::around(0.0, 0.0, 1.0, 1.0, half)
                } else {
                    Bounds::around(x0, y0, x1, y1, half)
                }
            }
        }
    }
}
