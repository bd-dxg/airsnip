// SPDX-License-Identifier: GPL-3.0-only
//! 配置读取、迁移与落盘（SYS-5）：`%APPDATA%\airsnip\config.toml`，
//! 字段缺省、引擎损坏与旧格式迁移都在这里；字段定义在 `super::Config`。

use std::path::PathBuf;

use super::Config;

impl Config {
    /// 配置目录：`%APPDATA%\airsnip`。
    pub fn config_dir() -> PathBuf {
        let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(appdata).join("airsnip")
    }

    /// 配置文件路径。
    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.toml")
    }

    /// 加载配置：文件缺失或解析失败时回退默认值（SYS-5）。
    pub fn load() -> Self {
        let mut cfg: Config = match std::fs::read_to_string(Self::config_path()) {
            Ok(text) => toml::from_str(&text).unwrap_or_default(),
            Err(_) => Config::default(),
        };
        // 迁移：旧版共享 modifiers（同时作用于两键）→ 拆分到各键
        let h = &mut cfg.hotkey;
        if h.legacy_modifiers != 0 && h.screenshot_modifiers == 0 && h.pin_modifiers == 0 {
            h.screenshot_modifiers = h.legacy_modifiers;
            h.pin_modifiers = h.legacy_modifiers;
        }
        // 迁移：0.13 开发期的整条路径模板 → 目录 + 文件名（ADR 0041）
        cfg.quick_save.migrate();
        // 迁移（EDT-19）：颜色组缩到 2 纯色 + 1 渐变，清掉指向旧色块的隐藏键
        cfg.toolbar.migrate_swatch_keys();
        cfg
    }

    /// 保存配置：自动创建目录，写入失败静默忽略。
    pub fn save(&self) {
        let text = toml::to_string_pretty(self).unwrap_or_default();
        let _ = std::fs::create_dir_all(Self::config_dir());
        let _ = std::fs::write(Self::config_path(), text);
    }
}
