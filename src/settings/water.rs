// SPDX-License-Identifier: GPL-3.0-only
//! 水印偏好（EDT-23）：跨截图记忆的类型 / 文字 / 图片路径 / 透明度 / 平铺状态。
//!
//! 只做运行时记忆，**不新增设置页面板**（ADR 0051）：设置面板已无竖向余量，
//! 而这些值都属于「上次怎么用就怎么用」的操作记忆，与色块 / 线型 / 字号同一套语义。

use serde::{Deserialize, Serialize};

use crate::editor::{self, WaterKind};

/// 跨截图记忆的静态槽（与 `editor::palette` 的 `colors_store` 同一套模式）：
/// 覆盖层线程结束时写入，主线程在 `WM_OVERLAY_DONE` 取出写回配置。
static WATER_SLOT: std::sync::Mutex<Option<WaterPrefs>> = std::sync::Mutex::new(None);

/// 存下本会话的水印偏好（覆盖层退出时调用）。
pub fn water_store(p: WaterPrefs) {
    if let Ok(mut slot) = WATER_SLOT.lock() {
        *slot = Some(p);
    }
}

/// 取出并清空（主线程写回配置时调用）。
pub fn water_take() -> Option<WaterPrefs> {
    WATER_SLOT.lock().ok().and_then(|mut s| s.take())
}

/// 水印偏好（`[water]` 段）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WaterPrefs {
    /// 上次用的内容类型（文字 / 图片）。
    pub kind: WaterKind,
    /// 上次的文字内容（空 = 还没输入过，下次拖框会直接进输入态）。
    pub text: String,
    /// 上次的图片路径（只存路径，像素按需解码并缓存；文件没了就静默不画）。
    pub image: Option<String>,
    /// 上次的透明度（0.05 ~ 1.0）。
    pub alpha: f32,
    /// 上次是否平铺。
    pub tile: bool,
}

impl Default for WaterPrefs {
    fn default() -> Self {
        Self {
            kind: WaterKind::Text,
            text: String::new(),
            image: None,
            alpha: editor::DEFAULT_ALPHA,
            tile: false,
        }
    }
}

impl WaterPrefs {
    /// 透明度夹到合法范围：手改配置写成 0 或 3 都不该让水印彻底消失 / 盖死底图。
    pub fn sanitized(mut self) -> Self {
        self.alpha = self.alpha.clamp(editor::ALPHA_RANGE.0, editor::ALPHA_RANGE.1);
        // NaN 经 clamp 仍是 NaN，直接落回默认
        if !self.alpha.is_finite() {
            self.alpha = editor::DEFAULT_ALPHA;
        }
        // 图片模式但没有路径：退回文字模式，否则「选了图片却永远画不出来」
        if self.kind == WaterKind::Image && self.image.is_none() {
            self.kind = WaterKind::Text;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 静态槽：存一次只能取一次，取出后归空（与色块 / 线型 / 徽标同套路）。
    #[test]
    fn prefs_slot_roundtrip() {
        let _ = water_take();
        let p = WaterPrefs {
            kind: WaterKind::Image,
            text: "内测版".into(),
            image: Some("a.png".into()),
            alpha: 0.3,
            tile: true,
        };
        water_store(p.clone());
        assert_eq!(water_take(), Some(p));
        assert_eq!(water_take(), None, "取出后应清空");
    }

    /// 手改配置里的怪值不能让水印消失或盖死底图（`Config::load` 的兜底是整份回退）。
    #[test]
    fn sanitize_clamps_alpha_and_falls_back_without_image() {
        let p = WaterPrefs {
            alpha: 0.0,
            kind: WaterKind::Image,
            ..Default::default()
        }
        .sanitized();
        assert!(p.alpha >= editor::ALPHA_RANGE.0);
        assert_eq!(p.kind, WaterKind::Text, "没有图片路径时退回文字模式");

        let nan = WaterPrefs {
            alpha: f32::NAN,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(nan.alpha, editor::DEFAULT_ALPHA);
    }

    /// 未知类型值不能报错（否则整份配置被 `Config::load` 回退默认）。
    #[test]
    fn unknown_kind_falls_back_to_text() {
        #[derive(Deserialize)]
        struct Probe {
            kind: WaterKind,
        }
        let p: Probe = toml::from_str("kind = \"video\"").unwrap();
        assert_eq!(p.kind, WaterKind::Text);
        let q: Probe = toml::from_str("kind = \"image\"").unwrap();
        assert_eq!(q.kind, WaterKind::Image);
    }
}
