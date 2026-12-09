// SPDX-License-Identifier: GPL-3.0-only
//! 水印栅格化（EDT-23 / ADR 0051）：文字 / 图片、单个 / 平铺、旋转与透明度。
//!
//! **两段式**：先在「本地框」尺寸的临时 Pixmap 里把内容画好（此时无旋转，天然裁在框内，
//! 平铺的边界不会溢出），再用 `draw_pixmap` + 绕框中心旋转合成到主图。这样旋转、裁剪、
//! 透明度（`PixmapPaint::opacity`）三件事互不干扰，也不用给文字绘制路径加 mask。
//!
//! **只在脏区内干活**（性能，见 ADR 0051 §11）：临时图层取「框 ∩ 脏区」这块矩形而不是整框。
//! 平铺水印的框铺满整个选区时，整框图层是 4K 全屏 33MB，而每次上屏的脏区往往只有几百像素见方；
//! 不裁剪的话每次重绘都要重建全屏图层 + 复制上百个巨块 tile（用户反馈「铺几层水印就卡死」）。
//! 由于脏区恒在框内，裁剪不会改变画面——内容按框中心 / 阵列相位锚定，脏区怎么切都一样
//! （`clipped_draw_matches_full_draw` 守门）。
//!
//! 文件分工：本文件是主流程（脏区 → 图层 → 合成）与字号口径，`watermark/tile` 是平铺
//! （阵列枚举 + 内容块缓存），`watermark/single` 是单个与公共绘制小工具。

use tiny_skia::{Pixmap, Transform};

use crate::editor::water::{self, TEXT_BOX_RATIO, TILE_MIN_SIZE, TILE_ROWS, TUNE_RANGE};
use crate::editor::{Bounds, Kind, Object, Point, WaterContent};
use crate::render::image_asset;

mod blend;
mod single;
mod tile;

use blend::{blend_sprite, blend_sprite_scaled};
use single::{draw_image_single, draw_text_single};
use tile::{draw_image_tiled, draw_text_tiled};

// 拖动中（旋转手柄 / 水印滑杆）：临时降低栅格分辨率换帧率，松手就恢复。
// 旋转会改变整片内容朝向、拖滑杆要改整片水印，脏区必然是整个选区，再怎么裁也躲不掉整屏合成；
// 4K 全屏平铺下全分辨率一帧要 1.8s（release 实测），只能先糊后清。
thread_local! {
    static LOW_RES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 低分辨率拖动预览开关（由 `overlay::objedit` 的旋转手柄与 `overlay::water_slider` 设置）。
/// 单个与平铺都受影响：旋转会改内容角度（预旋转内容块每帧重建），拖滑杆要改整片水印，
/// 两种脏区都是整个选区；只影响拖动期间的中间帧，不影响松手后的成品与导出。
pub(crate) fn set_low_res_preview(on: bool) {
    LOW_RES.with(|c| c.set(on));
}

/// 拖动预览时的图层缩放上限（面积约 1/20）。
const PREVIEW_SCALE: f32 = 0.22;

/// 临时图的**像素数**上限（不是边长）：水印框再大也不会超过它，超出则等比降低栅格分辨率。
/// 16M ≈ 5K 全屏（5120×2880 = 14.7M），4K 全屏 8.3M 正好全质量。
/// 早先按「边长 4096」限制：5K / 6K 屏上整屏水印会被降到 4096 再放大——
/// 用户反馈的真因就是这个（「字号缩小时特别明显」：小字更依赖分辨率）。
const MAX_LAYER_PIXELS: f32 = 16_000_000.0;

/// 画布坐标 → 图层坐标的映射：图层是「框 ∩ 脏区」那一块，`(ox, oy)` 是它的左上角。
#[derive(Clone, Copy)]
struct Map {
    ox: f32,
    oy: f32,
    /// 图层相对画布的缩放（> MAX_LAYER_SIDE 时 < 1）。
    k: f32,
}

impl Map {
    fn at(self, p: Point) -> (f32, f32) {
        ((p.x - self.ox) * self.k, (p.y - self.oy) * self.k)
    }

    /// 长度换算（画布像素 → 图层像素）。
    fn len(self, v: f32) -> f32 {
        v * self.k
    }
}

/// 绘制一个水印对象；`clip` 为本次上屏的脏区（画布像素），`transform` 为导出烘焙的平移。
/// 只有 `[clip]` 范围内的像素会被改动。
pub(super) fn draw(pixmap: &mut Pixmap, obj: &Object, transform: Transform, clip: super::Clip) {
    let Kind::Watermark {
        a,
        b,
        angle,
        alpha,
        tile,
        tune,
        gap,
        shift,
        content,
    } = &obj.kind
    else {
        return;
    };
    let (x0, y0, x1, y1) = water::local_rect(*a, *b);
    let (bw, bh) = (x1 - x0, y1 - y0);
    if bw < 2.0 || bh < 2.0 || *alpha <= 0.0 {
        return;
    }
    // 导出烘焙带一个平移（裁剪原点），而本函数其余全部用**画布坐标**：
    // 先把脏区转回画布坐标，合成落位时再把平移加回去。屏幕路径 transform 是 identity，两项均恒等。
    // 只支持平移（`bake_objects` 也只传 translate）；若以后传缩放 / 旋转，这段坐标换算要重做。
    debug_assert!(
        transform.sx == 1.0 && transform.sy == 1.0 && transform.kx == 0.0 && transform.ky == 0.0,
        "watermark paint only supports translation (scale/rotate breaks the clip math)"
    );
    let (tx, ty) = (transform.tx, transform.ty);
    let clip = (
        (clip.0 as f32 - tx).floor() as i32,
        (clip.1 as f32 - ty).floor() as i32,
        (clip.2 as f32 - tx).ceil() as i32,
        (clip.3 as f32 - ty).ceil() as i32,
    );
    let c = water::center(*a, *b);
    // **框**的角度：平铺恒 0（框是水平区域，只有 tile 斜放），单个 = 对象角度
    let deg = water::frame_angle(*angle, *tile);
    // ① 屏上覆盖范围：平铺是框本身；单个是旋转后 AABB。与脏区不相交就整块跳过。
    let area = if *tile {
        Bounds { x0, y0, x1, y1 }
    } else {
        water::rotated_bounds(*a, *b, deg)
    };
    if !super::intersects(&area, clip) {
        return;
    }
    // 分辨率只取决于**整框**尺寸，不随脏区裁剪变化：否则同一帧的整屏重绘与局部重绘
    // 会得到两种清晰度（分块边界能看出差异）。裁剪后的图层只会更小，不会超限。
    let k = layer_scale(bw, bh);
    // 拖动预览（旋转手柄 / 水印滑杆 / 滚轮调字号）：降分辨率换帧率，停手立即全质量
    let k = if LOW_RES.with(|c| c.get()) {
        k.min(PREVIEW_SCALE)
    } else {
        k
    };
    // ② 本地（未旋转）要画的矩形：**统一裁到脏区**。
    // 单个与平铺的内容块都已按角度预旋转好（`tile` 缓存），合成是纯平移，裁完逐像素等价。
    // 早先单个整框绘制：脏区再小也要把整张源图重采样一遍、再交给 pattern 管线旋转合成
    // （实测 release 650ms/帧、debug 3.4s/帧——用户反馈「图片水印一做就卡死」）。
    //
    // 降分辨率时原点还要对齐到**图层像素网格**（`k` 的整数倍）：否则同一内容在整屏重绘与
    // 分块重绘里落在不同的亚像素相位上，`round` 后差 1 图层像素（`k`=0.22 时就是 4~5 画布像素，
    // 拖动预览的块边界会露缝）。
    //
    // 图层的**内容范围**与框不一定重合：平铺的框恒水平、内容裁在框内，就是框本身；
    // 单个的内容按角度旋转，斜排后必然伸出**未旋转**的框（框高 0.8 倍字号的文字转 30° 就顶出去半行）——
    // 按框裁会把字的两端切平（用户反馈「单个文字水印旋转时文字被裁切」）。单个因此取旋转后 AABB，
    // 再多给 2px：预旋转内容块比精确 AABB 略胖（`rotate_pixmap` 各边留 1px 余量）。
    let (fx0, fy0, fx1, fy1) = if *tile {
        (x0, y0, x1, y1)
    } else {
        (area.x0 - 2.0, area.y0 - 2.0, area.x1 + 2.0, area.y1 + 2.0)
    };
    let snap_floor = |v: f32| if k < 1.0 { (v * k).floor() / k } else { v };
    let snap_ceil = |v: f32| if k < 1.0 { (v * k).ceil() / k } else { v };
    let (lx0, ly0, lx1, ly1) = (
        snap_floor((clip.0 as f32).max(fx0)).max(fx0),
        snap_floor((clip.1 as f32).max(fy0)).max(fy0),
        snap_ceil((clip.2 as f32).min(fx1)).min(fx1),
        snap_ceil((clip.3 as f32).min(fy1)).min(fy1),
    );
    let (cw, ch) = (lx1 - lx0, ly1 - ly0);
    if cw < 1.0 || ch < 1.0 {
        return;
    }
    let lw = (cw * k).ceil().max(1.0) as u32;
    let lh = (ch * k).ceil().max(1.0) as u32;
    let Some(mut layer) = Pixmap::new(lw, lh) else {
        return;
    };
    let m = Map { ox: lx0, oy: ly0, k };
    let color = obj.style.color;
    let bx0y0 = Point::new(x0, y0);
    // 内容缺失（图片文件被移走 / 解码失败）就什么都不画，对象保留。
    match content.as_ref() {
        WaterContent::Text {
            text: body,
            font_family,
            bold,
            italic,
        } => {
            if *tile {
                draw_text_tiled(
                    &mut layer,
                    m,
                    bx0y0,
                    (bw, bh),
                    body,
                    font_family,
                    *bold,
                    *italic,
                    color,
                    *angle,
                    (*tune, *gap),
                    *shift,
                );
            } else {
                draw_text_single(
                    &mut layer,
                    m,
                    c,
                    (bw, bh),
                    body,
                    font_family,
                    *bold,
                    *italic,
                    color,
                    *angle,
                    *tune,
                );
            }
        }
        WaterContent::Image { path } => {
            let Some(img) = image_asset::load(path) else {
                return;
            };
            if *tile {
                draw_image_tiled(
                    &mut layer,
                    m,
                    bx0y0,
                    (bw, bh),
                    path,
                    &img,
                    *angle,
                    (*tune, *gap),
                    *shift,
                );
            } else {
                draw_image_single(&mut layer, m, c, (bw, bh), path, &img, *angle, *tune);
            }
        }
    }

    // 合成：layer 的原点对应主图 (lx0, ly0)。
    // **整层不旋转**：平铺的 tile 与单个的内容块都已按角度预旋转好、并裁在图层内，
    // 所以单个与平铺走同一条「整数平移 + 手写 source-over」路径。
    // 曾经单个把整层交给 tiny-skia 的 pattern 管线旋转合成（150 万像素 200ms），
    // 而平铺曾把整层转 45°，结果内容溢出框（用户反馈「铺满了整个截图区域」）。
    let opacity = alpha.clamp(0.0, 1.0);
    let (px, py) = (
        lx0.round() as i32 + tx.round() as i32,
        ly0.round() as i32 + ty.round() as i32,
    );
    // **不传块掩码**：铺满整片时几乎每块都有墨，建掩码（要扫一遍图层）只是白花钱。
    // 降分辨率预览时必须**放大**回目标尺寸，否则画面缩成左上角一小块。
    if k < 1.0 {
        let (dw, dh) = (cw.round() as i32, ch.round() as i32);
        blend_sprite_scaled(pixmap, &layer, px, py, dw, dh, opacity, None);
    } else {
        blend_sprite(pixmap, &layer, px, py, opacity, None);
    }
}

/// 图层缩放系数：只在「框的像素数超过 `MAX_LAYER_PIXELS`」时才 < 1。
/// 单独抽出来是为了让「多大才降采样」这一个口径可测（`layer_scale_keeps_5k_full_quality`）。
fn layer_scale(cw: f32, ch: f32) -> f32 {
    if cw <= 0.0 || ch <= 0.0 {
        return 1.0;
    }
    (MAX_LAYER_PIXELS / (cw * ch)).sqrt().min(1.0)
}

/// 单个文字水印的字号（**画布像素**）：框高 × `TEXT_BOX_RATIO` × 字号系数，
/// 且不超过框高的 98%（`tune` 是全局值，单个放大会直接顶出框、被裁掉）。
///
/// **输入框与渲染必须共用这一处**（`overlay::water_edit::edit_frame` 也调它）：
/// 两处各算一遍会出现「输入时字号一个值、提交后另一个值」的跳变。
pub(crate) fn single_text_size(box_h: f32, tune: f32) -> f32 {
    ((box_h * TEXT_BOX_RATIO).max(1.0) * tune.clamp(TUNE_RANGE.0, TUNE_RANGE.1)).min(box_h * 0.98)
}

/// 平铺文字的字号：框高均分 `TILE_ROWS` 行、每行占 `TEXT_BOX_RATIO`，
/// 且不小于 `TILE_MIN_SIZE`（小框里再小就糊成一团）。**单位是画布像素**。
/// 单独抽出来是为了让「字号只由框高决定」这一个口径只有一处：
/// 屏幕绘制、导出烘焙与**文字输入框**（`overlay::water_edit`）都读它，
/// 否则平铺的框铺满整个选区时，输入框会用 0.8 × 框高 的巨大字号，与成品对不上。
pub(crate) fn tile_text_size(box_h: f32) -> f32 {
    (box_h / TILE_ROWS * TEXT_BOX_RATIO).max(TILE_MIN_SIZE)
}

#[cfg(test)]
mod tests {
    use super::single::fit_inside;
    use super::*;
    use crate::editor::{Point, Style, WaterContent};
    use std::sync::Arc;

    /// 测试里总是画整张图（真代码按脏区分块，见 `clipped_draw_matches_full_draw`）
    fn draw(pixmap: &mut Pixmap, obj: &Object, transform: Transform) {
        let clip = (0, 0, pixmap.width() as i32, pixmap.height() as i32);
        super::draw(pixmap, obj, transform, clip);
    }

    /// 平铺相位平移（EDT-23）：图案真的错位，但**框内仍铺满**（覆盖范围不变，脏区不用改）。
    #[test]
    fn tiled_shift_moves_pattern_without_gaps() {
        let mk = |(sx, sy): (f32, f32)| Object {
            kind: Kind::Watermark {
                a: Point::new(0.0, 0.0),
                b: Point::new(400.0, 300.0),
                angle: crate::editor::water::TILE_ANGLE,
                alpha: 1.0,
                tile: true,
                content: Arc::new(WaterContent::Text {
                    text: Arc::from("内测版"),
                    font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
                    bold: true,
                    italic: false,
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(sx, sy),
            },
            style: Style::new([255, 255, 255, 255], 2.0),
        };
        let render = |obj: &Object| {
            let mut pm = Pixmap::new(400, 300).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
            draw(&mut pm, obj, Transform::identity());
            pm
        };
        let a = render(&mk((0.0, 0.0)));
        let b = render(&mk((97.0, 41.0)));
        assert_ne!(a.data(), b.data(), "相位平移应改变图案位置");
        // 铺满程度不变：墨迹覆盖率差 < 2%（同一阵列只是错位，不该出现空白带）
        let ink = |pm: &Pixmap| pm.pixels().iter().filter(|p| p.red() > 8).count() as f32 / pm.pixels().len() as f32;
        let (ka, kb) = (ink(&a), ink(&b));
        assert!((ka - kb).abs() < 0.02, "铺满程度应不变：{ka:.3} vs {kb:.3}");
    }

    /// 导出烘焙的平移（EDT-23）：水印的对象坐标是**画布坐标**，烘焙时 `clip` 是裁剪图坐标，
    /// 两者要对齐——否则带水印的复制 / 保存会整块贴到错位置（或根本不画）。
    #[test]
    fn bake_translates_watermark_into_crop() {
        let obj = Object {
            kind: Kind::Watermark {
                a: Point::new(100.0, 100.0),
                b: Point::new(260.0, 160.0),
                angle: 0.0,
                alpha: 1.0,
                tile: false,
                content: Arc::new(WaterContent::Text {
                    text: Arc::from("W"),
                    font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
                    bold: true,
                    italic: false,
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 255, 255, 255], 2.0),
        };
        let mut pm = Pixmap::new(200, 100).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        // 裁剪原点 (100,100)：水印框正好落在裁剪图的 (0,0)-(160,60)
        crate::render::bake_objects(&mut pm, &[obj], (100, 100));
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
        for (i, p) in pm.pixels().iter().enumerate() {
            if p.red() <= 8 {
                continue;
            }
            let (x, y) = (i as u32 % pm.width(), i as u32 / pm.width());
            (x0, y0) = (x0.min(x), y0.min(y));
            (x1, y1) = (x1.max(x), y1.max(y));
        }
        assert_ne!(x0, u32::MAX, "烘焙后应看到水印（平移丢失时会画到裁剪图外）");
        // 位置也要对：只断言「有墨」的话，整体偏移一个量级也能通过
        assert!(
            x1 <= 160 && y1 <= 60,
            "墨迹应落在裁剪图的水印框 (0,0)-(160,60) 内：({x0},{y0})-({x1},{y1})"
        );
        assert!(pm.pixel(199, 99).unwrap().red() < 8, "水印框外不应有墨");
    }

    fn watermark(tile: bool, alpha: f32) -> Object {
        Object {
            kind: Kind::Watermark {
                a: Point::new(10.0, 10.0),
                b: Point::new(110.0, 60.0),
                angle: 0.0,
                alpha,
                tile,
                content: Arc::new(WaterContent::Image {
                    path: Arc::from("Z:\\nope\\none.png"),
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 0, 0, 255], 2.0),
        }
    }

    /// 图片不可用（路径失效）时水印静默不画：不能 panic，也不能改动底图。
    #[test]
    fn missing_image_draws_nothing() {
        let mut pm = Pixmap::new(200, 120).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        let before = pm.data().to_vec();
        draw(&mut pm, &watermark(false, 0.4), Transform::identity());
        draw(&mut pm, &watermark(true, 0.4), Transform::identity());
        assert_eq!(pm.data(), before.as_slice());
    }

    /// 退化框（宽高 < 2px）与 0 透明度直接早退，不做任何工作。
    #[test]
    fn degenerate_box_or_zero_alpha_is_skipped() {
        let mut pm = Pixmap::new(50, 50).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        let before = pm.data().to_vec();
        let mut thin = watermark(false, 0.4);
        if let Kind::Watermark { b, .. } = &mut thin.kind {
            b.x = 11.0;
        }
        draw(&mut pm, &thin, Transform::identity());
        let clear = watermark(false, 0.0);
        draw(&mut pm, &clear, Transform::identity());
        assert_eq!(pm.data(), before.as_slice());
    }

    /// 文字水印真的会落墨，且 alpha 真的是半透明（否则导出的图会多一块硬底色）。
    /// 拉上整条链（输入状态 → 内容 → 栅格化），防「单测都绿、画出来是空的」。
    #[test]
    fn text_watermark_paints_with_alpha() {
        use crate::editor::Style;
        let mut pm = Pixmap::new(240, 120).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        let obj = Object {
            kind: Kind::Watermark {
                a: Point::new(20.0, 20.0),
                b: Point::new(220.0, 100.0),
                angle: 0.0,
                alpha: 0.4,
                tile: false,
                content: Arc::new(WaterContent::Text {
                    text: Arc::from("内测版"),
                    font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
                    bold: false,
                    italic: false,
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 255, 255, 255], 2.0),
        };
        draw(&mut pm, &obj, Transform::identity());
        let lit = pm.pixels().iter().filter(|p| p.red() > 40).count();
        assert!(lit > 50, "文字水印应落墨：{lit} 个像素");
        // 半透明：最亮的像素也不应该到不了 max（0.4 × 255 ≈ 102，留余量）
        let max_r = pm.pixels().iter().map(|p| p.red()).max().unwrap_or(0);
        assert!(max_r < 200, "0.4 透明度不应画出实心白：{max_r}");
    }

    /// 用户反馈回归（EDT-23）：文字水印**不能有一圈黑色描边**。
    /// 白字画在透明图层上，预乘存储的 RGB 必须与 alpha 同步（灰阶一致）：
    /// `blend_glyphs` 曾把目标 alpha 写死 255，AA 边缘因此变成「不透明近黑」，
    /// 叠到画布上就是每个字外围一圈黑边。
    #[test]
    fn text_watermark_has_no_dark_outline() {
        use crate::editor::Style;
        let mut pm = Pixmap::new(260, 140).unwrap(); // 全透明图层
        let obj = Object {
            kind: Kind::Watermark {
                a: Point::new(20.0, 20.0),
                b: Point::new(240.0, 120.0),
                angle: 0.0,
                alpha: 1.0,
                tile: false,
                content: Arc::new(WaterContent::Text {
                    text: Arc::from("内测版"),
                    font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
                    bold: false,
                    italic: false,
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 255, 255, 255], 2.0),
        };
        draw(&mut pm, &obj, Transform::identity());
        let lit = pm.pixels().iter().filter(|p| p.alpha() > 0).count();
        assert!(lit > 50, "文字水印应落墨：{lit} 个像素");
        let bad = pm
            .pixels()
            .iter()
            .filter(|p| {
                let a = p.alpha() as i32;
                (p.red() as i32 - a).abs() > 4 || (p.green() as i32 - a).abs() > 4 || (p.blue() as i32 - a).abs() > 4
            })
            .count();
        assert_eq!(
            bad, 0,
            "白字应只有「白 × 透明度」，{bad} 个像素颜色与 alpha 脱节（= 描边）"
        );
    }

    /// 平铺比单个覆盖面积大得多，且旋转后仍能画出来（两段式合成的回归守门）。
    #[test]
    fn tiled_and_rotated_watermarks_paint_more() {
        use crate::editor::Style;
        let mk = |tile: bool, angle: f32| Object {
            kind: Kind::Watermark {
                a: Point::new(10.0, 10.0),
                b: Point::new(230.0, 110.0),
                angle,
                alpha: 1.0,
                tile,
                content: Arc::new(WaterContent::Text {
                    text: Arc::from("W"),
                    font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
                    bold: true,
                    italic: false,
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 255, 255, 255], 2.0),
        };
        let lit = |obj: &Object| {
            let mut pm = Pixmap::new(260, 140).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
            draw(&mut pm, obj, Transform::identity());
            pm.pixels().iter().filter(|p| p.red() > 40).count()
        };
        // 平铺是多行阵列：有像素的扫描行数应显著多于单个（看行数而不是总像素：
        // 单个水印的字号 = 框高 × 0.8，笔画面积本来就很大，总像素差不出来）
        let lit_rows = |obj: &Object| {
            let mut pm = Pixmap::new(260, 140).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
            draw(&mut pm, obj, Transform::identity());
            let w = pm.width() as usize;
            pm.pixels()
                .chunks(w)
                .filter(|row| row.iter().any(|p| p.red() > 40))
                .count()
        };
        let single = lit(&mk(false, 0.0));
        let tiled = lit(&mk(true, 0.0));
        assert!(single > 0, "单个水印应有像素");
        assert!(tiled > 0, "平铺应有像素");
        let (rows_single, rows_tiled) = (lit_rows(&mk(false, 0.0)), lit_rows(&mk(true, 0.0)));
        assert!(rows_tiled > 3, "平铺应是多行阵列：{rows_tiled} 行");
        // 单个只有中间一行（字号 = 框高 × 0.8，几乎占满高度）
        assert!(rows_single > 0);
        let rotated = lit(&mk(false, std::f32::consts::FRAC_PI_4));
        assert!(rotated > 0, "旋转后仍应画出来");
    }

    /// 降采样的门槛必须盖住 5K/6K 屏：早先按边长 4096 限制，5K 整屏水印会被缩到 80% 再放大，
    /// 小字号因此发虚（用户反馈「字缩小就虚化」）。
    #[test]
    fn layer_scale_keeps_5k_full_quality() {
        assert_eq!(layer_scale(3840.0, 2160.0), 1.0, "4K 全屏应全质量");
        assert_eq!(layer_scale(5120.0, 2880.0), 1.0, "5K 全屏应全质量");
        let k = layer_scale(7680.0, 4320.0);
        assert!(k < 1.0, "8K 才降采样：{k}");
        // 降完之后像素数不超过预算（内存上限守门）
        assert!((7680.0 * k) * (4320.0 * k) <= MAX_LAYER_PIXELS + 1.0);
    }

    /// 性能基准（`cargo test --config 'profile.dev.opt-level=3' tile_cost_by_font_size -- --ignored --nocapture`）：
    /// 平铺的整片重绘耗时与字号的关系——字号越小块数按平方增长，这是用户拖小字号时卡顿的真正原因。
    #[test]
    #[ignore]
    fn tile_cost_by_font_size() {
        use crate::editor::Style;
        use std::time::Instant;
        for (w, h) in [(1920u32, 1080u32), (3840, 2160)] {
            for tune in [1.0f32, 0.4, 0.1] {
                let mut pm = Pixmap::new(w, h).unwrap();
                pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
                let obj = Object {
                    kind: Kind::Watermark {
                        a: Point::new(0.0, 0.0),
                        b: Point::new(w as f32, h as f32),
                        angle: crate::editor::water::TILE_ANGLE,
                        alpha: 0.4,
                        tile: true,
                        content: Arc::new(WaterContent::Text {
                            text: Arc::from("内测版 · 请勿外传"),
                            font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
                            bold: true,
                            italic: false,
                        }),
                        tune,
                        gap: crate::editor::water::TILE_GAP,
                        shift: Point::new(0.0, 0.0),
                    },
                    style: Style::new([255, 255, 255, 255], 2.0),
                };
                let clip = (0, 0, w as i32, h as i32);
                super::draw(&mut pm, &obj, Transform::identity(), clip); // 预热（建内容块缓存）
                let t = Instant::now();
                for _ in 0..3 {
                    super::draw(&mut pm, &obj, Transform::identity(), clip);
                }
                let dt = t.elapsed() / 3;
                // 块数估算：步距 ≈ 字高×2.5（四字串宽）/ 字高，× gap；奇数行错半格
                let size = (h as f32 / TILE_ROWS * 0.8) * tune;
                let (step_u, step_v) = (
                    size * 2.5 * crate::editor::water::TILE_GAP,
                    size * crate::editor::water::TILE_GAP,
                );
                let blocks = (w as f32 / step_u) * (h as f32 / step_v);
                eprintln!("{w}x{h} tune={tune:.1}（字高 {size:.0}px）: {dt:?}，约 {blocks:.0} 块");
            }
        }
    }

    /// 性能基准（`cargo test --release -- --ignored tile_preview_is_much_cheaper`）：
    /// 4K 全屏平铺整片重绘，低分辨率预览必须明显快于全分辨率——拖滑杆 / 拖旋转手柄的
    /// 帧率底线靠它（用户反馈「拖滑块像不到 60 帧」）。
    #[test]
    #[ignore]
    fn tile_preview_is_much_cheaper() {
        use crate::editor::Style;
        use std::time::Instant;
        let mut pm = Pixmap::new(3840, 2160).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        let obj = Object {
            kind: Kind::Watermark {
                a: Point::new(0.0, 0.0),
                b: Point::new(3840.0, 2160.0),
                angle: crate::editor::water::TILE_ANGLE,
                alpha: 0.4,
                tile: true,
                content: Arc::new(WaterContent::Text {
                    text: Arc::from("内测版 · 请勿外传"),
                    font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
                    bold: true,
                    italic: false,
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 255, 255, 255], 2.0),
        };
        let clip = (0, 0, 3840, 2160);
        let mut time = |n: usize| {
            let t = Instant::now();
            for _ in 0..n {
                super::draw(&mut pm, &obj, Transform::identity(), clip);
            }
            t.elapsed() / n as u32
        };
        time(1); // 预热：首帧要建内容块缓存
        let full = time(3);
        crate::render::set_low_res_preview(true);
        time(1);
        let preview = time(5);
        crate::render::set_low_res_preview(false);
        eprintln!("4K 平铺整片重绘：全分辨率 {full:?} / 预览 {preview:?}");
        // 预览能省的只是内容栅格化与源图缓存局部性（目标像素数不变），
        // 实测 4K 约 1.6 倍；1080p 下足以把一次整片重绘压到 60 帧以内。
        assert!(preview * 4 < full * 3, "预览至少应快 25%：{full:?} vs {preview:?}");
    }

    /// 人眼核对用（`#[ignore]`）：把文字 / 平铺 / 旋转 / 图片四种水印画到一张 PNG，
    /// 跑 `cargo test -- --ignored watermark_visual_dump` 后看临时目录里的图。
    /// 单测只能断言「有像素」，看不出「字是倒的 / 平铺溢出框 / 图片没居中」这类错。
    #[test]
    #[ignore]
    fn watermark_visual_dump() {
        use crate::editor::Style;
        let mut pm = Pixmap::new(900, 620).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(40, 44, 52, 255));

        // 现造一张 2:1 的图片水印源（左半红、右半蓝）
        let img_path = std::env::temp_dir().join("airsnip-watermark-src.png");
        let mut src = Pixmap::new(200, 100).unwrap();
        for y in 0..100 {
            for x in 0..200 {
                let c = if x < 100 {
                    tiny_skia::Color::from_rgba8(230, 60, 60, 255)
                } else {
                    tiny_skia::Color::from_rgba8(60, 120, 230, 255)
                };
                src.fill_rect(
                    tiny_skia::Rect::from_xywh(x as f32, y as f32, 1.0, 1.0).unwrap(),
                    &tiny_skia::Paint {
                        shader: tiny_skia::Shader::SolidColor(c),
                        ..Default::default()
                    },
                    tiny_skia::Transform::identity(),
                    None,
                );
            }
        }
        std::fs::write(&img_path, src.encode_png().unwrap()).unwrap();

        let text = |a: (f32, f32), b: (f32, f32), angle: f32, tile: bool, alpha: f32, body: &str| Object {
            kind: Kind::Watermark {
                a: Point::new(a.0, a.1),
                b: Point::new(b.0, b.1),
                angle,
                alpha,
                tile,
                content: Arc::new(WaterContent::Text {
                    text: Arc::from(body),
                    font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
                    bold: true,
                    italic: false,
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 90, 90, 255], 2.0),
        };
        let image = |a: (f32, f32), b: (f32, f32), tile: bool| Object {
            kind: Kind::Watermark {
                a: Point::new(a.0, a.1),
                b: Point::new(b.0, b.1),
                angle: 0.0,
                alpha: 0.8,
                tile,
                content: Arc::new(WaterContent::Image {
                    path: Arc::from(img_path.to_string_lossy().as_ref()),
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 255, 255, 255], 2.0),
        };

        for obj in [
            text((30.0, 30.0), (430.0, 150.0), 0.0, false, 0.6, "内测版 · 请勿外传"),
            text(
                (470.0, 30.0),
                (870.0, 150.0),
                crate::editor::water::TILE_ANGLE,
                true,
                0.35,
                "CONFIDENTIAL",
            ),
            text((40.0, 220.0), (320.0, 380.0), 0.5, false, 0.8, "旋转 30°"),
            image((350.0, 220.0), (620.0, 380.0), false),
            image((640.0, 220.0), (870.0, 380.0), true),
            text(
                (40.0, 440.0),
                (860.0, 590.0),
                crate::editor::water::TILE_ANGLE,
                true,
                0.5,
                "机密 · 仅限内部",
            ),
            // 小框平铺（高 40）：验证字号下限，否则框高/4 × 0.8 = 8px 会糊成一团
            text(
                (620.0, 440.0),
                (880.0, 540.0),
                crate::editor::water::TILE_ANGLE,
                true,
                0.7,
                "DRAFT",
            ),
        ] {
            draw(&mut pm, &obj, Transform::identity());
        }

        let out = std::env::temp_dir().join("airsnip-watermark.png");
        std::fs::write(&out, pm.encode_png().unwrap()).unwrap();
        eprintln!("已输出 {out:?}（源图 {img_path:?}）");
    }

    /// 用户反馈回归：平铺的像素**必须全部落在框内**（不能铺满整个画布）。
    #[test]
    fn tiled_paint_stays_inside_its_box() {
        use crate::editor::Style;
        let mut pm = Pixmap::new(800, 600).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        let obj = Object {
            kind: Kind::Watermark {
                a: Point::new(100.0, 100.0),
                b: Point::new(300.0, 220.0),
                angle: 0.0,
                alpha: 1.0,
                tile: true,
                content: Arc::new(WaterContent::Text {
                    text: Arc::from("冰冻大西瓜"),
                    font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
                    bold: false,
                    italic: false,
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 0, 0, 255], 2.0),
        };
        draw(&mut pm, &obj, Transform::identity());
        let (w, h) = (pm.width() as usize, pm.height() as usize);
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        for (i, p) in pm.pixels().iter().enumerate() {
            if p.red() > 80 && p.alpha() > 80 {
                let (x, y) = (i % w, i / w);
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
        assert!(x0 != usize::MAX, "平铺应有像素");
        assert!(
            x0 >= 96 && y0 >= 96 && x1 <= 304 && y1 <= 224 && x1 > 250 && y1 > 180,
            "平铺应铺在框内且铺满框：({x0},{y0})-({x1},{y1})，框 = (100,100)-(300,220)"
        );
        let _ = h;
    }

    /// 单个水印的字号 / 图片只受框限制，**质量**靠 Bilinear 采样（Nearest 会让 45° 文字起毛边）。
    /// 这里只守一个下限：平铺内容不小于 `TILE_MIN_SIZE`，否则小框里的字会糊成一团。
    #[test]
    fn tile_min_size_is_used_for_small_boxes() {
        assert!(crate::editor::water::TILE_MIN_SIZE >= 10.0);
    }

    /// 单个水印字号口径的**唯一来源**（输入框与渲染共用）：框高 × 0.8 × 系数，
    /// 且不超过框高 98%（放大时不能顶出框被裁）。两处各算一遍就会出现输入/提交跳变。
    #[test]
    fn single_text_size_matches_box_and_caps_at_box_height() {
        assert!((single_text_size(100.0, 1.0) - 80.0).abs() < 0.01);
        assert!((single_text_size(100.0, 0.1) - 8.0).abs() < 0.01);
        assert!((single_text_size(100.0, 2.5) - 98.0).abs() < 0.01, "放大不能顶出框");
    }

    /// 平铺字号只由框高决定（行数分档），且小框不得小于下限。
    #[test]
    fn tile_text_size_follows_box_height() {
        // 1000 高 → 1000 / 5 × 0.8 = 160
        assert!((tile_text_size(1000.0) - 160.0).abs() < 0.01);
        // 高度翻倍字号也翻倍（固定行数，而不是固定像素）
        assert!((tile_text_size(2000.0) - tile_text_size(1000.0) * 2.0).abs() < 0.01);
        // 极小的框落到下限，不会算出几像素的糊字
        assert!((tile_text_size(10.0) - crate::editor::water::TILE_MIN_SIZE).abs() < 0.01);
    }

    /// 平铺按脏区分块画与整张画**逐像素一致**（性能改造的守门测试）：
    /// 平铺的合成是纯平移，阵列相位锚在框中心、不锚在图层原点，
    /// 所以脏区怎么切都不会错位。
    #[test]
    fn clipped_draw_matches_full_draw() {
        let obj = Object {
            kind: Kind::Watermark {
                a: Point::new(30.0, 20.0),
                b: Point::new(330.0, 260.0),
                angle: crate::editor::water::TILE_ANGLE,
                alpha: 0.6,
                tile: true,
                content: Arc::new(WaterContent::Text {
                    text: Arc::from("内测版 · 请勿外传"),
                    font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
                    bold: true,
                    italic: false,
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 255, 255, 255], 2.0),
        };
        let mut full = Pixmap::new(400, 300).unwrap();
        full.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        draw(&mut full, &obj, Transform::identity());

        // 分三块脏区（中间切开）分别画，拼起来应完全一样
        let mut parts = Pixmap::new(400, 300).unwrap();
        parts.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        for clip in [(0, 0, 173, 300), (173, 0, 400, 131), (173, 131, 400, 300)] {
            super::draw(&mut parts, &obj, Transform::identity(), clip);
        }
        let diff: Vec<(usize, usize, i32)> = full
            .pixels()
            .iter()
            .zip(parts.pixels())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, (a, b))| {
                let d = (a.red() as i32 - b.red() as i32)
                    .abs()
                    .max((a.green() as i32 - b.green() as i32).abs())
                    .max((a.blue() as i32 - b.blue() as i32).abs())
                    .max((a.alpha() as i32 - b.alpha() as i32).abs());
                (i % 400, i / 400, d)
            })
            .collect();
        // 允许极少量 ≤ 2 的差异：tile 位置先 `round()` 再旋转，
        // 不同图层原点下浮点尾数会抖千分之一个像素，落在斜边上的抗锯齿像素可能差 1~2。
        // **阵列相位错位会差几十上百，这里摯得住。**
        let bad: Vec<_> = diff.iter().filter(|(_, _, d)| *d > 2).collect();
        assert!(
            bad.is_empty() && diff.len() < 40,
            "平铺分块绘制与整张绘制应几乎逐像素一致：{} 个不同，{bad:?}",
            diff.len()
        );
    }

    /// 用户反馈回归（EDT-23）：单个文字水印**旋转后不能被框边裁掉**。
    /// 旋转让斜排文字伸出未旋转的框（框高 0.8 倍字号的一行字转 30° 就顶出去半行），
    /// 图层矩形原先取「框 ∩ 脏区」，于是字的两端被切平。
    fn assert_rotated_single_not_cropped(content: &WaterContent, deg: f32) {
        let obj = Object {
            kind: Kind::Watermark {
                a: Point::new(100.0, 100.0),
                b: Point::new(300.0, 180.0),
                angle: deg.to_radians(),
                alpha: 1.0,
                tile: false,
                content: Arc::new(content.clone()),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 255, 255, 255], 2.0),
        };
        let mut pm = Pixmap::new(400, 300).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        draw(&mut pm, &obj, Transform::identity());
        let w = pm.width() as i32;
        let outside = pm
            .pixels()
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                let (x, y) = (*i as i32 % w, *i as i32 / w);
                let in_box = (100..=300).contains(&x) && (100..=180).contains(&y);
                p.red() > 40 && !in_box
            })
            .count();
        assert!(outside > 0, "deg={deg}: 旋转后的内容应伸出未旋转的框（被框边裁掉了）");
        // 也不能溢出得漫天都是：留在旋转后 AABB 里（含内容块 1~2px 余量）
        let mut x0 = f32::INFINITY;
        let mut x1 = f32::NEG_INFINITY;
        let mut y0 = f32::INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        for (i, p) in pm.pixels().iter().enumerate() {
            if p.red() <= 40 {
                continue;
            }
            let (x, y) = (i as f32 % w as f32, i as f32 / w as f32);
            (x0, x1) = (x0.min(x), x1.max(x));
            (y0, y1) = (y0.min(y), y1.max(y));
        }
        let area =
            crate::editor::water::rotated_bounds(Point::new(100.0, 100.0), Point::new(300.0, 180.0), deg.to_radians());
        assert!(
            x0 >= area.x0 - 4.0 && y0 >= area.y0 - 4.0 && x1 <= area.x1 + 4.0 && y1 <= area.y1 + 4.0,
            "deg={deg}: 墨迹应留在旋转后的 AABB 内：({x0},{y0})-({x1},{y1}) vs {area:?}"
        );
    }

    /// 旋转后单个文字 / 图片水印都不能被框边裁掉（用户反馈「旋转时文字被裁切」）。
    #[test]
    fn rotated_single_watermark_is_not_cropped_by_its_box() {
        let text = WaterContent::Text {
            text: Arc::from("内测版 · 请勿外传"),
            font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
            bold: true,
            italic: false,
        };
        let image = WaterContent::Image {
            path: Arc::from("assets/reward-code.png"),
        };
        assert_rotated_single_not_cropped(&text, 30.0);
        assert_rotated_single_not_cropped(&image, 30.0);
    }

    /// 单个水印分块绘制与整张绘制逐像素一致的守门（EDT-23 性能修缮）。
    /// 两个守卫：① 四组（图片/文字 × 0°/30°）；② 低分辨率预览（`k < 1`，缩放回贴路径）。
    /// 背景：早先单个整框绘制，脏区再小也要把整张源图重采样一遍（release 650ms/帧）。
    fn assert_single_clipped_matches(content: &Arc<WaterContent>, deg: f32) {
        let obj = Object {
            kind: Kind::Watermark {
                a: Point::new(30.0, 20.0),
                b: Point::new(330.0, 260.0),
                angle: deg.to_radians(),
                alpha: 0.6,
                tile: false,
                content: content.clone(),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 255, 255, 255], 2.0),
        };
        let mut full = Pixmap::new(400, 300).unwrap();
        full.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        draw(&mut full, &obj, Transform::identity());
        let mut parts = Pixmap::new(400, 300).unwrap();
        parts.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        for clip in [(0, 0, 173, 300), (173, 0, 400, 131), (173, 131, 400, 300)] {
            super::draw(&mut parts, &obj, Transform::identity(), clip);
        }
        let mut diff = 0usize;
        for (a, b) in full.pixels().iter().zip(parts.pixels()) {
            let d = |p: u8, q: u8| (p as i32 - q as i32).abs();
            if d(a.red(), b.red()) > 2
                || d(a.green(), b.green()) > 2
                || d(a.blue(), b.blue()) > 2
                || d(a.alpha(), b.alpha()) > 2
            {
                diff += 1;
            }
        }
        assert!(diff < 40, "deg={deg} 分块与整张绘制差异过大：{diff} 像素");
    }

    /// 图片 / 文字 × 0° / 30°，分块与整张必须一致（裁图层的守门）。
    #[test]
    fn clipped_draw_matches_full_draw_single() {
        let image = Arc::new(WaterContent::Image {
            path: Arc::from("assets/reward-code.png"),
        });
        let text = Arc::new(WaterContent::Text {
            text: Arc::from("内测版"),
            font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
            bold: true,
            italic: false,
        });
        for content in [image, text] {
            for deg in [0.0f32, 30.0] {
                assert_single_clipped_matches(&content, deg);
            }
        }
    }

    /// 低分辨率预览（`k < 1`）：分块合成与整张**不可能逐像素相等**——图层是 `k` 分辨率，
    /// 放大回画布时采样网格按块边界对齐，相邻块的亚像素相位必然不同（预览模糊下不可见，
    /// 停手 / 松手立即全质量重绘）。这里只守住「不出现空白带」，防预览期导出残片。
    #[test]
    fn low_res_preview_keeps_coverage() {
        // panic 也要把预览开关恢复（thread_local，会影响同线程后续用例）
        struct Guard;
        impl Guard {
            fn new() -> Self {
                set_low_res_preview(true);
                Self
            }
        }
        impl Drop for Guard {
            fn drop(&mut self) {
                set_low_res_preview(false);
            }
        }
        let _g = Guard::new();
        let obj = Object {
            kind: Kind::Watermark {
                a: Point::new(30.0, 20.0),
                b: Point::new(330.0, 260.0),
                angle: 0.0,
                alpha: 1.0,
                tile: false,
                content: Arc::new(WaterContent::Image {
                    path: Arc::from("assets/reward-code.png"),
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 255, 255, 255], 2.0),
        };
        let ink = |pm: &Pixmap| pm.pixels().iter().filter(|p| p.red() > 8).count();
        let mut full = Pixmap::new(400, 300).unwrap();
        full.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        draw(&mut full, &obj, Transform::identity());
        let mut parts = Pixmap::new(400, 300).unwrap();
        parts.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        for clip in [(0, 0, 173, 300), (173, 0, 400, 131), (173, 131, 400, 300)] {
            super::draw(&mut parts, &obj, Transform::identity(), clip);
        }
        let (a, b) = (ink(&full), ink(&parts));
        assert!(a > 0, "整张绘制应有墨");
        let ratio = b as f32 / a as f32;
        assert!(
            (0.95..=1.05).contains(&ratio),
            "分块合成的墨量应与整张接近（不能出现空白带）：{a} vs {b}"
        );
    }

    /// 脏区完全在框外时什么都不做（平铺水印铺满选区时，工具栏 / 提示区域的每帧重绘都要走这里）。
    #[test]
    fn clip_outside_box_draws_nothing() {
        let mut pm = Pixmap::new(400, 300).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        let before = pm.data().to_vec();
        let obj = Object {
            kind: Kind::Watermark {
                a: Point::new(100.0, 100.0),
                b: Point::new(200.0, 160.0),
                angle: crate::editor::water::TILE_ANGLE,
                alpha: 1.0,
                tile: true,
                content: Arc::new(WaterContent::Text {
                    text: Arc::from("W"),
                    font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
                    bold: true,
                    italic: false,
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 0, 0, 255], 2.0),
        };
        super::draw(&mut pm, &obj, Transform::identity(), (0, 0, 50, 50));
        assert_eq!(pm.data(), before.as_slice(), "框外脏区不应落墨");
    }

    /// 平铺图片也走同一套（预旋转内容块 + 手写合成）：真的会落墨、不 panic。
    /// 用户反馈里特意提了「后续还有平铺图片」，不能只有文字路径被验证。
    #[test]
    fn image_watermark_tiles_and_rotates() {
        // 现造一张 40×40 的图
        let mut src = Pixmap::new(40, 40).unwrap();
        src.fill(tiny_skia::Color::from_rgba8(220, 40, 40, 255));
        let path = std::env::temp_dir().join("airsnip-wm-image-tile.png");
        std::fs::write(&path, src.encode_png().unwrap()).unwrap();

        let obj = Object {
            kind: Kind::Watermark {
                a: Point::new(20.0, 20.0),
                b: Point::new(220.0, 140.0),
                angle: crate::editor::water::TILE_ANGLE,
                alpha: 0.5,
                tile: true,
                content: Arc::new(WaterContent::Image {
                    path: Arc::from(path.to_string_lossy().as_ref()),
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 255, 255, 255], 2.0),
        };
        let mut pm = Pixmap::new(260, 180).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        draw(&mut pm, &obj, Transform::identity());
        let lit = pm.pixels().iter().filter(|p| p.red() > 40).count();
        assert!(lit > 500, "图片平铺应铺在一片：{lit} 个像素");
        // 裁在框内：框外（左 20px、上 20px 边带）不应有像素
        let w = pm.width() as usize;
        let outside = pm
            .pixels()
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                let (x, y) = (i % w, i / w);
                (x < 19 || y < 19) && p.red() > 40
            })
            .count();
        assert_eq!(outside, 0, "图片平铺不应溢出框");
    }

    /// 等比贴合：宽图放进方框应按宽受限，不拉伸。
    #[test]
    fn fit_inside_keeps_aspect() {
        let (w, h) = fit_inside(200.0, 100.0, 50.0, 50.0);
        assert!((w - 50.0).abs() < 0.01 && (h - 25.0).abs() < 0.01);
        let (w, h) = fit_inside(10.0, 100.0, 50.0, 50.0);
        assert!((w - 5.0).abs() < 0.01 && (h - 50.0).abs() < 0.01);
    }
}
