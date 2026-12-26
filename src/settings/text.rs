// SPDX-License-Identifier: GPL-3.0-only
//! 文字默认样式（issue #320 / ADR 0066）：记住上次使用的字体族、字号、粗体、斜体、描边开关。
//! 手写容错反序列化（ADR 0047）：字段类型不对或超界只回落该字段的默认值，不让整份配置重置。

use serde::{Deserialize, Serialize};

use crate::editor::{DEFAULT_FONT_FAMILY, DEFAULT_FONT_SIZE, FONT_SIZE_RANGE};

/// 新建文本的默认样式。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TextPrefs {
    /// 字体族名（系统字体枚举里的名字）。
    pub font_family: String,
    /// 字号（物理像素，夹在 `FONT_SIZE_RANGE` 内）。
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
    /// ADR 0066：自动反色描边开关。
    pub stroke: bool,
}

impl Default for TextPrefs {
    fn default() -> Self {
        Self {
            font_family: DEFAULT_FONT_FAMILY.to_string(),
            font_size: DEFAULT_FONT_SIZE,
            bold: false,
            italic: false,
            stroke: false,
        }
    }
}

/// 容错反序列化：逐字段解析，任何非法值（类型不对 / 空字体名 / 非有限数字）只回落该字段默认，
/// 字号超界夹取；整段不是表时整段回落默认。绝不返回 `Err` 拖累 `Config` 其它字段。
impl<'de> Deserialize<'de> for TextPrefs {
    fn deserialize<D>(d: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let Ok(raw) = toml::Value::deserialize(d) else {
            return Ok(Self::default());
        };
        let toml::Value::Table(t) = raw else {
            return Ok(Self::default());
        };
        let mut p = Self::default();
        if let Some(name) = t.get("font_family").and_then(|v| v.as_str()) {
            let name = name.trim();
            if !name.is_empty() {
                p.font_family = name.to_string();
            }
        }
        if let Some(v) = t.get("font_size") {
            let num = v.as_float().or_else(|| v.as_integer().map(|i| i as f64));
            if let Some(f) = num.filter(|f| f.is_finite()) {
                p.font_size = (f as f32).clamp(FONT_SIZE_RANGE.0, FONT_SIZE_RANGE.1);
            }
        }
        p.bold = t.get("bold").and_then(|v| v.as_bool()).unwrap_or(false);
        p.italic = t.get("italic").and_then(|v| v.as_bool()).unwrap_or(false);
        p.stroke = t.get("stroke").and_then(|v| v.as_bool()).unwrap_or(false);
        Ok(p)
    }
}

/// 覆盖层线程改过的文字默认样式：主线程在截图结束时取出并写回配置
/// （同 `editor::line_store` / `editor::line_take` 的模式）。
static PREFS: std::sync::Mutex<Option<TextPrefs>> = std::sync::Mutex::new(None);

/// 记录当前文字默认样式（覆盖层线程调用）。
pub fn prefs_store(p: TextPrefs) {
    if let Ok(mut g) = PREFS.lock() {
        *g = Some(p);
    }
}

/// 取出并清空记录的文字默认样式（主线程写回配置用）。
pub fn prefs_take() -> Option<TextPrefs> {
    PREFS.lock().ok().and_then(|mut g| g.take())
}
