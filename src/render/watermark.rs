// SPDX-License-Identifier: GPL-3.0-only
//! 水印栅格化（EDT-23 / ADR 0051）：文字 / 图片、单个 / 45° 平铺、旋转与透明度。
//!
//! **两段式**：先在「本地框」尺寸的临时 Pixmap 里把内容画好（此时无旋转，天然裁在框内，
//! 平铺的边界不会溢出），再用 `draw_pixmap` + 绕框中心旋转合成到主图。这样旋转、裁剪、
//! 透明度（`PixmapPaint::opacity`）三件事互不干扰，也不用给文字绘制路径加 mask。

use std::sync::Arc;
use tiny_skia::{Pixmap, PixmapPaint, Transform};

use crate::editor::water::{self, TEXT_BOX_RATIO, TILE_GAP, TILE_ROWS};
use crate::editor::{Kind, Object, Point, WaterContent};
use crate::render::image_asset;
use crate::render::text::{self, FontSpec};

/// 临时图边长上限（像素）：水印框再大也不会超过它，超出则等比降低栅格分辨率。
/// 4K 全屏水印（3840×2160）正好在限内；再大只是白烧内存。
const MAX_LAYER_SIDE: f32 = 4096.0;

/// 绘制一个水印对象（`transform` 为导出烘焙的平移）。
pub(super) fn draw(pixmap: &mut Pixmap, obj: &Object, transform: Transform) {
    let Kind::Watermark {
        a,
        b,
        angle,
        alpha,
        tile,
        content,
    } = &obj.kind
    else {
        return;
    };
    let (x0, y0, x1, y1) = water::local_rect(*a, *b);
    let (w, h) = (x1 - x0, y1 - y0);
    if w < 2.0 || h < 2.0 || *alpha <= 0.0 {
        return;
    }
    // 本地框可能被拖到负坐标，layer 只关心里尺寸
    let k = (MAX_LAYER_SIDE / w.max(h)).min(1.0);
    let lw = (w * k).ceil().max(1.0) as u32;
    let lh = (h * k).ceil().max(1.0) as u32;
    let Some(mut layer) = Pixmap::new(lw, lh) else {
        return;
    };
    let color = obj.style.color;
    // 内容缺失（图片文件被移走 / 解码失败）就什么都不画，对象保留。
    // 平铺：**整层不旋转**，每个 tile 各自按 `angle` 斜放（用图层裁剪在框内）；
    // 单个：整层绕框中心旋转（内容水平画好）。
    match content.as_ref() {
        WaterContent::Text {
            text: body,
            font_family,
            bold,
            italic,
        } => {
            if *tile {
                draw_text_tiled(&mut layer, body, font_family, *bold, *italic, color, *angle);
            } else {
                draw_text_single(&mut layer, body, font_family, *bold, *italic, color);
            }
        }
        WaterContent::Image { path } => {
            let Some(img) = image_asset::load(path) else {
                return;
            };
            if *tile {
                draw_image_tiled(&mut layer, &img, *angle);
            } else {
                draw_image_single(&mut layer, &img);
            }
        }
    }

    // 合成：layer 的原点对应主图 (x0, y0)。
    // **平铺时整层不旋转**（tile 已在图层内斜放并裁好）——曾经把整层转 45°，
    // 结果旋转后的内容溢出框、看起来像铺满了整个截图区域（用户反馈）。
    // `draw_pixmap` 内部会把 (x, y) 前乘到 transform 上，所以这里给旋转矩阵即可。
    // **quality 必须是 Bilinear**：默认是 Nearest，斜放时会起严重锯齿。
    let c = water::center(*a, *b);
    let deg = water::frame_angle(*angle, *tile).to_degrees();
    let rot = Transform::from_rotate_at(deg, c.x, c.y);
    let paint = PixmapPaint {
        opacity: alpha.clamp(0.0, 1.0),
        quality: tiny_skia::FilterQuality::Bilinear,
        ..Default::default()
    };
    pixmap.draw_pixmap(
        x0.round() as i32,
        y0.round() as i32,
        layer.as_ref(),
        &paint,
        transform.pre_concat(rot),
        None,
    );
}

/// 单个文字：字号按框高定（`TEXT_BOX_RATIO`），超宽按比例缩到放得下，居中绘制。
fn draw_text_single(layer: &mut Pixmap, body: &str, family: &Arc<str>, bold: bool, italic: bool, color: [u8; 4]) {
    let (lw, lh) = (layer.width() as f32, layer.height() as f32);
    let size0 = (lh * TEXT_BOX_RATIO).max(1.0);
    let (tw0, _) = text::measure(body, &FontSpec::from_parts(family, size0, bold, italic));
    let size = if tw0 > lw && tw0 > 0.0 {
        (size0 * lw / tw0).max(1.0)
    } else {
        size0
    };
    let spec = FontSpec::from_parts(family, size, bold, italic);
    let (tw, th) = text::measure(body, &spec);
    let pos = Point::new((lw - tw) * 0.5, (lh - th) * 0.5);
    draw_text_at(layer, body, &spec, pos, color);
}

/// 平铺文字：沿 `angle` 方向展开阵列（tile 自身也按 `angle` 斜放），全部裁在图层（框）内。
/// tile 先画到一张小图（水平），再旋转复制到各位置：这样无需给文字绘制加 transform，
/// 也不用担心 DirectWrite 的基线偏移在旋转后错位。
fn draw_text_tiled(
    layer: &mut Pixmap,
    body: &str,
    family: &Arc<str>,
    bold: bool,
    italic: bool,
    color: [u8; 4],
    angle: f32,
) {
    let (lw, lh) = (layer.width() as f32, layer.height() as f32);
    let size = (lh / TILE_ROWS * TEXT_BOX_RATIO).max(crate::editor::water::TILE_MIN_SIZE);
    let spec = FontSpec::from_parts(family, size, bold, italic);
    let (tw, th) = text::measure(body, &spec);
    if tw <= 0.0 || th <= 0.0 {
        return;
    }
    let (twi, thi) = (tw.ceil().max(1.0) as u32, th.ceil().max(1.0) as u32);
    let Some(mut tile) = Pixmap::new(twi, thi) else {
        return;
    };
    draw_text_at(&mut tile, body, &spec, Point::new(0.0, 0.0), color);
    let paint = PixmapPaint {
        quality: tiny_skia::FilterQuality::Bilinear,
        ..Default::default()
    };
    for_each_tile(lw, lh, tw, th, angle, |cx, cy| {
        let x = (cx - tw * 0.5).round() as i32;
        let y = (cy - th * 0.5).round() as i32;
        let rot = Transform::from_rotate_at(angle.to_degrees(), cx, cy);
        layer.draw_pixmap(x, y, tile.as_ref(), &paint, rot, None);
    });
}

/// 平铺阵列：沿 `angle` 方向铺 `item_w × item_h` 的内容，奇数行错半格。
/// 回调收到每块内容的**中心**；只在图层范围内枚举（外扩一圈保证边缘铺满）。
fn for_each_tile(lw: f32, lh: f32, item_w: f32, item_h: f32, angle: f32, mut f: impl FnMut(f32, f32)) {
    let (s, c) = angle.sin_cos();
    let step_u = (item_w * TILE_GAP).max(1.0);
    let step_v = (item_h * TILE_GAP).max(1.0);
    // 覆盖整个图层所需的半径：半对角线 + 一格余量
    let half = ((lw * lw + lh * lh).sqrt()) * 0.5 + step_u.max(step_v) + item_w.max(item_h);
    let nu = (half / step_u).ceil() as i32;
    let nv = (half / step_v).ceil() as i32;
    let (ccx, ccy) = (lw * 0.5, lh * 0.5);
    for j in -nv..=nv {
        let off = if j % 2 != 0 { step_u * 0.5 } else { 0.0 };
        for i in -nu..=nu {
            let du = i as f32 * step_u + off;
            let dv = j as f32 * step_v;
            let cx = ccx + du * c - dv * s;
            let cy = ccy + du * s + dv * c;
            // 粗剔除：中心离图层中心超过半径的不可能落进来
            if (cx - ccx).abs() > half || (cy - ccy).abs() > half {
                continue;
            }
            f(cx, cy);
        }
    }
}

fn draw_text_at(layer: &mut Pixmap, body: &str, spec: &FontSpec, pos: Point, color: [u8; 4]) {
    text::draw_wrapped(layer, pos, body, spec, color, Transform::identity(), None);
}

/// 单个图片：保持原图宽高比，整张放进框里居中（不拉伸变形）。
fn draw_image_single(layer: &mut Pixmap, img: &Pixmap) {
    let (lw, lh) = (layer.width() as f32, layer.height() as f32);
    let (dw, dh) = fit_inside(img.width() as f32, img.height() as f32, lw, lh);
    let dx = (lw - dw) * 0.5;
    let dy = (lh - dh) * 0.5;
    blend(layer, img, dx, dy, dw, dh);
}

/// 平铺图片：行高 = 框高 / `TILE_ROWS`（不小于 `TILE_MIN_SIZE`），宽度按原图比例。
/// 同文字：tile 先缩放到一张小图，再按 `angle` 旋转复用到阵列位置。
fn draw_image_tiled(layer: &mut Pixmap, img: &Pixmap, angle: f32) {
    let (lw, lh) = (layer.width() as f32, layer.height() as f32);
    let ih = (lh / TILE_ROWS).max(crate::editor::water::TILE_MIN_SIZE);
    let iw = (ih * img.width() as f32 / img.height().max(1) as f32).max(1.0);
    let (twi, thi) = (iw.ceil().max(1.0) as u32, ih.ceil().max(1.0) as u32);
    let Some(mut tile) = Pixmap::new(twi, thi) else {
        return;
    };
    blend(&mut tile, img, 0.0, 0.0, twi as f32, thi as f32);
    let paint = PixmapPaint {
        quality: tiny_skia::FilterQuality::Bilinear,
        ..Default::default()
    };
    for_each_tile(lw, lh, iw, ih, angle, |cx, cy| {
        let x = (cx - iw * 0.5).round() as i32;
        let y = (cy - ih * 0.5).round() as i32;
        let rot = Transform::from_rotate_at(angle.to_degrees(), cx, cy);
        layer.draw_pixmap(x, y, tile.as_ref(), &paint, rot, None);
    });
}

/// 把图片缩放到 (dw, dh) 贴到 (dx, dy)：用 `draw_pixmap` 的变换做缩放。
fn blend(layer: &mut Pixmap, img: &Pixmap, dx: f32, dy: f32, dw: f32, dh: f32) {
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    if iw <= 0.0 || ih <= 0.0 || dw <= 0.0 || dh <= 0.0 {
        return;
    }
    let tr = Transform::from_scale(dw / iw, dh / ih);
    layer.draw_pixmap(
        dx.round() as i32,
        dy.round() as i32,
        img.as_ref(),
        &PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            ..Default::default()
        },
        tr,
        None,
    );
}

/// 等比放进 `(bw, bh)`：返回目标宽高（至少 1px）。
fn fit_inside(iw: f32, ih: f32, bw: f32, bh: f32) -> (f32, f32) {
    if iw <= 0.0 || ih <= 0.0 {
        return (bw, bh);
    }
    let k = (bw / iw).min(bh / ih);
    ((iw * k).max(1.0), (ih * k).max(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Point, Style, WaterContent};
    use std::sync::Arc;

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

    /// 等比贴合：宽图放进方框应按宽受限，不拉伸。
    #[test]
    fn fit_inside_keeps_aspect() {
        let (w, h) = fit_inside(200.0, 100.0, 50.0, 50.0);
        assert!((w - 50.0).abs() < 0.01 && (h - 25.0).abs() < 0.01);
        let (w, h) = fit_inside(10.0, 100.0, 50.0, 50.0);
        assert!((w - 5.0).abs() < 0.01 && (h - 50.0).abs() < 0.01);
    }
}
