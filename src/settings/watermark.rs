// SPDX-License-Identifier: GPL-3.0-only
//! 自动水印预设（issue #313）：四角固定文字 + `{datetime}` 占位符，普通截图完成后自动贴上。
//! 配置一律容错反序列化（ADR 0047）：旧配置缺字段、手动改坏类型都不能让整份配置回退默认。

use serde::{Deserialize, Deserializer, Serialize};

use crate::editor::WaterCorner;
use crate::editor::water::{CORNER_FONT_RATIO, CORNER_FONT_RATIO_MAX, CORNER_FONT_RATIO_MIN};

/// 底色不透明度默认值：60%（能看清文字又不死黑）。
pub const BG_ALPHA_DEFAULT: f32 = 0.6;
/// 文字颜色默认值：纯白（叠在半透明黑底上对比最强）。
pub const DEFAULT_COLOR: [u8; 4] = [255, 255, 255, 255];
/// 占位符（不区分大小写）：替换为截图时刻的本地时间。
pub const DATETIME_TOKEN: &str = "{datetime}";

/// 自动水印预设：全局一套（四角内容 + 共用样式）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WatermarkPreset {
    /// 左上角文本（空 = 该角不挂）。
    pub top_left: String,
    /// 右上角文本。
    pub top_right: String,
    /// 左下角文本。
    pub bottom_left: String,
    /// 右下角文本。
    pub bottom_right: String,
    /// 字体族名（空 = 跟随文本工具默认字体）。
    pub font: String,
    /// 文字颜色（alpha 恒按不透明处理）。
    #[serde(deserialize_with = "de_color")]
    pub color: [u8; 4],
    /// 黑色圆角底的透明度 0..=1。
    #[serde(deserialize_with = "de_alpha")]
    pub bg_alpha: f32,
    /// 字号相对图幅短边的比例（默认 2.5%，可调 1%–6%）。
    #[serde(deserialize_with = "de_ratio")]
    pub font_ratio: f32,
}

impl Default for WatermarkPreset {
    fn default() -> Self {
        Self {
            top_left: String::new(),
            top_right: String::new(),
            bottom_left: String::new(),
            bottom_right: String::new(),
            font: crate::editor::DEFAULT_FONT_FAMILY.to_string(),
            color: DEFAULT_COLOR,
            bg_alpha: BG_ALPHA_DEFAULT,
            font_ratio: CORNER_FONT_RATIO,
        }
    }
}

impl WatermarkPreset {
    /// 某角的文本（不可变）。
    pub fn corner(&self, c: WaterCorner) -> &str {
        match c {
            WaterCorner::TopLeft => &self.top_left,
            WaterCorner::TopRight => &self.top_right,
            WaterCorner::BottomLeft => &self.bottom_left,
            WaterCorner::BottomRight => &self.bottom_right,
        }
    }

    /// 改动某角文本。
    pub fn set_corner(&mut self, c: WaterCorner, text: String) {
        match c {
            WaterCorner::TopLeft => self.top_left = text,
            WaterCorner::TopRight => self.top_right = text,
            WaterCorner::BottomLeft => self.bottom_left = text,
            WaterCorner::BottomRight => self.bottom_right = text,
        }
    }

    /// 四角是否全空（空即不加自动水印，无总开关）。
    pub fn is_empty(&self) -> bool {
        WaterCorner::ALL.iter().all(|c| self.corner(*c).trim().is_empty())
    }

    /// 实际使用的字体族：配置为空 / 全空白时回落到默认字体。
    pub fn font_family(&self) -> String {
        let f = self.font.trim();
        if f.is_empty() {
            crate::editor::DEFAULT_FONT_FAMILY.to_string()
        } else {
            f.to_string()
        }
    }

    /// 底色透明度夹到 0..=1（NaN 回默认）。
    pub fn bg_alpha_clamped(&self) -> f32 {
        if self.bg_alpha.is_finite() {
            self.bg_alpha.clamp(0.0, 1.0)
        } else {
            BG_ALPHA_DEFAULT
        }
    }

    /// 不透明文字色（alpha 固定 255）。
    pub fn text_color(&self) -> [u8; 4] {
        [self.color[0], self.color[1], self.color[2], 255]
    }

    /// 字号比例夹到 1%–6%（NaN 回默认）。
    pub fn font_ratio_clamped(&self) -> f32 {
        if self.font_ratio.is_finite() {
            self.font_ratio.clamp(CORNER_FONT_RATIO_MIN, CORNER_FONT_RATIO_MAX)
        } else {
            CORNER_FONT_RATIO
        }
    }
}

/// 颜色容错：任意类型 / 长度都回落到默认白；合法数组按 3 或 4 段读取。
fn de_color<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 4], D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Any {
        Arr(Vec<i64>),
        Other(serde::de::IgnoredAny),
    }
    Ok(match Any::deserialize(d)? {
        Any::Arr(v) if v.len() >= 3 => [
            v[0].clamp(0, 255) as u8,
            v[1].clamp(0, 255) as u8,
            v[2].clamp(0, 255) as u8,
            v.get(3).copied().unwrap_or(255).clamp(0, 255) as u8,
        ],
        _ => DEFAULT_COLOR,
    })
}

/// 透明度容错：任意类型 / 越界都回落或夹紧，不影响其余配置。
fn de_alpha<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Any {
        F(f64),
        I(i64),
        Other(serde::de::IgnoredAny),
    }
    let v = match Any::deserialize(d)? {
        Any::F(f) => f as f32,
        Any::I(i) => i as f32,
        Any::Other(_) => BG_ALPHA_DEFAULT,
    };
    Ok(if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        BG_ALPHA_DEFAULT
    })
}

/// 字号比例容错：任意类型 / 越界都回落或夹紧，不影响其余配置。
fn de_ratio<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Any {
        F(f64),
        I(i64),
        Other(serde::de::IgnoredAny),
    }
    let v = match Any::deserialize(d)? {
        Any::F(f) => f as f32,
        Any::I(i) => i as f32,
        Any::Other(_) => return Ok(CORNER_FONT_RATIO),
    };
    Ok(if v.is_finite() {
        v.clamp(CORNER_FONT_RATIO_MIN, CORNER_FONT_RATIO_MAX)
    } else {
        CORNER_FONT_RATIO
    })
}

/// 把模板里的 `{datetime}`（ASCII 大小写不敏感）全部替换成 `stamp`；其余字符原样保留。
pub fn expand_datetime(template: &str, stamp: &str) -> String {
    let lower = template.to_ascii_lowercase();
    let bytes = template.as_bytes();
    let mut out = String::with_capacity(template.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if lower[i..].starts_with(DATETIME_TOKEN) {
            out.push_str(stamp);
            i += DATETIME_TOKEN.len();
        } else {
            let Some(ch) = template[i..].chars().next() else {
                break;
            };
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// 截图时刻的本地时间字符串：固定 `YYYY-MM-DD HH:MM:SS`（全语言统一，各段补零两位）。
pub fn local_stamp() -> String {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

/// 覆盖层线程滚轮调过的字号比例：主线程在截图结束时取出并写回配置（同 `palette::colors_store`）。
static FONT_RATIO: std::sync::Mutex<Option<f32>> = std::sync::Mutex::new(None);

/// 记录本次调过的字号比例（覆盖层线程调用）。
pub fn font_ratio_store(r: f32) {
    if let Ok(mut g) = FONT_RATIO.lock() {
        *g = Some(r);
    }
}

/// 取出并清空记录的字号比例（主线程写回配置用）。
pub fn font_ratio_take() -> Option<f32> {
    FONT_RATIO.lock().ok().and_then(|mut g| g.take())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_memory_roundtrip() {
        assert_eq!(font_ratio_take(), None, "初始应为空");
        font_ratio_store(0.035);
        assert_eq!(font_ratio_take(), Some(0.035));
        assert_eq!(font_ratio_take(), None, "取出后应清空");
    }

    #[test]
    fn default_preset_is_empty_and_sane() {
        let p = WatermarkPreset::default();
        assert!(p.is_empty(), "默认四角全空 = 不加水印");
        assert_eq!(p.font_family(), crate::editor::DEFAULT_FONT_FAMILY);
        assert_eq!(p.text_color(), [255, 255, 255, 255]);
        assert!((p.bg_alpha_clamped() - BG_ALPHA_DEFAULT).abs() < 1e-6);
        assert!((p.font_ratio_clamped() - CORNER_FONT_RATIO).abs() < 1e-6);
    }

    #[test]
    fn placeholder_is_replaced_case_insensitively() {
        let stamp = "2026-12-23 21:59:08";
        assert_eq!(expand_datetime("{datetime}", stamp), "2026-12-23 21:59:08");
        assert_eq!(
            expand_datetime("截图于 {DateTime} @{DATETIME}", stamp),
            "截图于 2026-12-23 21:59:08 @2026-12-23 21:59:08"
        );
        // 无占位符的固定文字原样输出；中文多字节字符不受大小写归一影响
        assert_eq!(expand_datetime("L_Monkey 固定", stamp), "L_Monkey 固定");
        assert_eq!(expand_datetime("{date}", stamp), "{date}");
    }

    #[test]
    fn stamp_format_is_zero_padded() {
        // 纯格式化校验：与 local_stamp 同格式（不依赖系统时钟），精到秒
        assert_eq!(
            format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", 2026, 3, 5, 9, 5, 7),
            "2026-03-05 09:05:07"
        );
    }

    #[test]
    fn bad_types_fall_back_without_failing_whole_preset() {
        let toml_text = r#"
            top_left = "{datetime}"
            color = "not-a-color"
            bg_alpha = "bad"
            font_ratio = "bad"
        "#;
        let p: WatermarkPreset = toml::from_str(toml_text).expect("坏字段不得让预设解析失败");
        assert_eq!(p.top_left, "{datetime}");
        assert_eq!(p.color, DEFAULT_COLOR);
        assert_eq!(p.bg_alpha, BG_ALPHA_DEFAULT);
        assert_eq!(p.font_ratio, CORNER_FONT_RATIO);
        // 越界透明度和整数色都能读；字号比例过大会夹回上限
        let p2: WatermarkPreset = toml::from_str("bg_alpha = 5\ncolor = [255, 0, 0]\nfont_ratio = 0.5").unwrap();
        assert_eq!(p2.bg_alpha, 1.0);
        assert_eq!(p2.color, [255, 0, 0, 255]);
        assert_eq!(p2.font_ratio, CORNER_FONT_RATIO_MAX);
    }
}
