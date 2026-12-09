// SPDX-License-Identifier: GPL-3.0-only
//! 色值浮层的几何与绘制（issue #255 / ADR 0055 §5）。
//!
//! 结构（对齐 PixPin 的信息密度，去掉本批不需要的「P: 切换全局/相对坐标」）：
//!
//! ```text
//! ┌─────────────────────────┐
//! │ ██  #1F2123             │  ← 色块 + 当前格式的数值
//! │ ( 488, 976 )            │  ← 准心屏幕坐标
//! │ Shift: 切换格式  C: 复制 │  ← 按键提示（次要色小字）
//! └─────────────────────────┘
//! ```
//!
//! **色块不是装饰**：自绘十字光标是实心画到中心的（`cursor/paint.rs` 的
//! `for d in -arm..=arm` 含 `d = 0`），中心像素被白点盖住，用户眼睛看不到它本色。
//! 色块是唯一能看见「准心那个像素到底什么颜色」的东西。
//!
//! 落点固定光标**右下**（不按上下空间翻转）：取色时鼠标一直在动，翻来翻去会让浮层跳，
//! 只做「四边钳进虚拟屏」。

use tiny_skia::{Pixmap, Transform};

use crate::editor::Point;
use crate::i18n::OverlayKey as K;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::overlay::ui::Ui;
use crate::render::text::{self as dwrite, FontSpec};
use crate::theme::Palette;

use super::Picker;

/// 光标到浮层的间距（避让十字光标本身：半臂 14 基准像素 + 描边）。
const OFFSET_BASE: f32 = 20.0;
/// 浮层内边距。
const PAD_BASE: f32 = 10.0;
/// 浮层圆角。
const RADIUS_BASE: f32 = 6.0;
/// 色块边长。
const SWATCH_BASE: f32 = 22.0;
/// 色块与数值的间距。
const SWATCH_GAP_BASE: f32 = 7.0;
/// 主行（色值）字号：**取色器最重要的信息**，要比尺寸提示（16 加粗）还大一号。
/// 这里曾经写 15 / 12 / 11，三行全偏小，用户实测反馈「下面的两排字体太小」（第二次踩同一个坑）。
const VALUE_FONT_BASE: f32 = 20.0;
/// 次行（坐标）字号：与工具栏第二行文字同级，不再往下缩。
const COORD_FONT_BASE: f32 = 15.0;
/// 提示行字号：与坐标行**同大**，备注文字不是「可以看不见」的文字。
const HINT_FONT_BASE: f32 = 15.0;
/// 行距。
const LINE_GAP_BASE: f32 = 5.0;
/// 离屏幕边缘的最小留白。
const MARGIN_BASE: f32 = 4.0;

/// 浮层内容：由 Picker 状态算出的三段文本。
struct Lines {
    value: String,
    coord: String,
    hint: String,
}

impl Lines {
    fn of(picker: &Picker, origin_x: i32, origin_y: i32) -> Option<Self> {
        Some(Self {
            value: picker.text()?,
            coord: picker.coord_text(origin_x, origin_y),
            hint: hint_text(),
        })
    }
}

/// 按键提示：中文 / 日文要短（浮层宽度直接受它约束），英文也刻意压短。
fn hint_text() -> String {
    format!("{}  {}", K::PickerHintFormat.text(), K::PickerHintCopy.text())
}

/// 浮层矩形：光标右下优先，四边钳进虚拟屏内。
///
/// 宽度取「色值行」与「提示行」里更宽的那个；色值行的宽度按**最长可能文本**估
/// （`rgb(255, 255, 255)` 是三种格式里最长的），否则切换格式时浮层会跟着变宽变窄、抖一下。
pub(super) fn layout(picker: &Picker, vw: i32, vh: i32, ui: Ui) -> Option<SelRect> {
    let lines = Lines::of(picker, 0, 0)?;
    let (w, h) = measure(&lines, ui);
    let offset = ui.px(OFFSET_BASE);
    let margin = ui.px(MARGIN_BASE);
    // 优先右下；右侧 / 下方放不下就往回收（不翻转到左上，避免浮层随光标跳）
    let x = (picker.rx + offset).clamp(margin, (vw - w - margin).max(margin));
    let y = (picker.ry + offset).clamp(margin, (vh - h - margin).max(margin));
    Some(SelRect { x, y, w, h })
}

/// 浮层的宽高（`layout` 与单测共用）。
fn measure(lines: &Lines, ui: Ui) -> (i32, i32) {
    let swatch = ui.f(SWATCH_BASE);
    let gap = ui.f(SWATCH_GAP_BASE);
    let pad = ui.f(PAD_BASE);
    let line_gap = ui.f(LINE_GAP_BASE);
    let value_spec = FontSpec::new(ui.f(VALUE_FONT_BASE));
    let coord_spec = FontSpec::new(ui.f(COORD_FONT_BASE));
    let hint_spec = FontSpec::new(ui.f(HINT_FONT_BASE));
    // 用最长的格式串量宽，切换格式时浮层不抖
    let longest = super::Format::ALL
        .iter()
        .map(|f| dwrite::measure(&f.render([255, 255, 255, 255]), &value_spec).0)
        .fold(0.0f32, f32::max);
    let value_w = swatch + gap + longest;
    let coord_w = dwrite::measure(&lines.coord, &coord_spec).0;
    let hint_w = dwrite::measure(&lines.hint, &hint_spec).0;
    let text_w = value_w.max(coord_w).max(hint_w);
    let (_, value_h) = dwrite::measure(&lines.value, &value_spec);
    let (_, coord_h) = dwrite::measure(&lines.coord, &coord_spec);
    let (_, hint_h) = dwrite::measure(&lines.hint, &hint_spec);
    let w = (text_w + pad * 2.0).ceil() as i32;
    let h = (pad * 2.0 + value_h.max(swatch) + line_gap + coord_h + line_gap + hint_h).ceil() as i32;
    (w.max(ui.px(60.0)), h)
}

/// 绘制浮层（屏幕显示层，**不进导出烘焙**）。
pub(super) fn render(pixmap: &mut Pixmap, picker: &Picker, origin_x: i32, origin_y: i32, ui: Ui, p: &Palette) {
    let Some(rect) = picker.rect else {
        return;
    };
    let Some(lines) = Lines::of(picker, origin_x, origin_y) else {
        return;
    };
    // 背景不透明：半透明底叠在暗图上会让小字发灰（同 `toolbar::tip`）
    let bg = [p.bg[0], p.bg[1], p.bg[2], 255];
    rounded_rect(pixmap, rect, ui.f(RADIUS_BASE), bg, Some(p.border));

    let pad = ui.f(PAD_BASE);
    let line_gap = ui.f(LINE_GAP_BASE);
    let swatch = ui.f(SWATCH_BASE);
    let gap = ui.f(SWATCH_GAP_BASE);
    let left = rect.x as f32 + pad;
    let mut top = rect.y as f32 + pad;

    // 1) 色块 + 色值
    if let Some(c) = picker.color {
        let sw = SelRect {
            x: left as i32,
            y: top as i32,
            w: swatch as i32,
            h: swatch as i32,
        };
        rounded_rect(pixmap, sw, ui.f(2.0), c, Some(p.swatch_border));
    }
    let value_spec = FontSpec::new(ui.f(VALUE_FONT_BASE));
    let (_, value_h) = dwrite::measure(&lines.value, &value_spec);
    // 文字垂直居中到色块
    let value_y = top + (swatch - value_h) / 2.0;
    dwrite::draw(
        pixmap,
        Point::new(left + swatch + gap, value_y),
        &lines.value,
        &value_spec,
        p.text,
        Transform::identity(),
    );
    top += swatch.max(value_h) + line_gap;

    // 2) 坐标（次级正文色：`icon_dim` 是「禁用态」色，两种主题低 alpha，用来画正文看不清）
    let coord_spec = FontSpec::new(ui.f(COORD_FONT_BASE));
    let (_, coord_h) = dwrite::measure(&lines.coord, &coord_spec);
    dwrite::draw(
        pixmap,
        Point::new(left, top),
        &lines.coord,
        &coord_spec,
        p.text_dim,
        Transform::identity(),
    );
    top += coord_h + line_gap;

    // 3) 按键提示（同上）
    let hint_spec = FontSpec::new(ui.f(HINT_FONT_BASE));
    dwrite::draw(
        pixmap,
        Point::new(left, top),
        &lines.hint,
        &hint_spec,
        p.text_dim,
        Transform::identity(),
    );
}

#[cfg(test)]
mod tests {
    use super::super::Format;
    use super::*;

    fn picker(rx: i32, ry: i32) -> Picker {
        Picker {
            rx,
            ry,
            format: Format::Hex,
            color: Some([31, 33, 35, 255]),
            rect: None,
        }
    }

    fn base() -> Ui {
        Ui::from_scale(1.0)
    }

    /// 字号不得退回「小字」档（项目反复踩的坑）：
    /// 用户两次反馈过外观字号偏小（一次是这个浮层）。这里把三条线的下限钉死：
    /// - 色值行要比尺寸提示（16 **加粗**）明显大，它才是用户要读的内容；
    /// - 坐标与提示行不得低于 15（工具栏第二行文字就是这个骨）——
    ///   备注文字不是「看不见也无所谓」的文字。
    #[test]
    fn fonts_are_not_tiny() {
        assert!(VALUE_FONT_BASE >= 18.0, "色值行 {VALUE_FONT_BASE} 太小，应 ≥ 18");
        assert!(
            COORD_FONT_BASE >= 15.0,
            "坐标行 {COORD_FONT_BASE} 太小，应 ≥ 15（不要再用 11/12 那档）"
        );
        assert!(HINT_FONT_BASE >= 15.0, "提示行 {HINT_FONT_BASE} 太小，应与坐标行同大");
    }

    /// 字号涨了，浮层也得跟着长——否则文字会溢出背景框。
    #[test]
    fn box_grows_with_the_fonts() {
        let p = picker(400, 300);
        let r = layout(&p, 1920, 1080, base()).expect("应有浮层");
        // 20px 色值行 + 两行 15px + 内边距 10 上下：不低于 90
        assert!(r.h >= 90, "浮层高度 {} 装不下三行大字", r.h);
        assert!(r.w >= 170, "浮层宽度 {} 装不下 rgb(255, 255, 255)", r.w);
    }

    /// ADR 0055 §5：浮层落在光标右下（不翻转），四边钳进虚拟屏。
    #[test]
    fn layout_sits_below_right_of_cursor_and_stays_inside() {
        let p = picker(400, 300);
        let r = layout(&p, 1920, 1080, base()).expect("有采样结果就该有浮层");
        assert!(r.x >= 400 && r.y >= 300, "应在光标右下：{r:?}");
        assert!(r.x + r.w <= 1920 && r.y + r.h <= 1080, "应完整落在屏内：{r:?}");

        // 光标贴右下角：钳回屏内，仍不从负坐标开始
        let p = picker(1915, 1075);
        let r = layout(&p, 1920, 1080, base()).expect("应仍有浮层");
        assert!(r.x + r.w <= 1920 && r.y + r.h <= 1080, "右下角应钳进屏内：{r:?}");
        assert!(r.x >= 0 && r.y >= 0, "不得从负坐标开始：{r:?}");
    }

    /// 没有采样结果（画布外）时不画浮层。
    #[test]
    fn no_layout_without_color() {
        let mut p = picker(10, 10);
        p.color = None;
        assert!(layout(&p, 1920, 1080, base()).is_none());
    }

    /// 切换格式时浮层宽度不变（按最长格式串量宽），否则光标旁的框会抖。
    #[test]
    fn width_is_stable_across_formats() {
        let mut widths = Vec::new();
        for f in Format::ALL {
            let mut p = picker(400, 300);
            p.format = f;
            let r = layout(&p, 1920, 1080, base()).expect("应有浮层");
            widths.push((f, r.w));
        }
        let first = widths[0].1;
        for (f, w) in &widths {
            assert_eq!(*w, first, "{f:?} 的浮层宽度与 HEX 不同：{w} vs {first}");
        }
    }
}
