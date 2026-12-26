// SPDX-License-Identifier: GPL-3.0-only
//! 配置读取、迁移与落盘（SYS-5 / ADR 0067）：程序所在目录的 `config.toml`
//! （不可写时回退 `%APPDATA%\airsnip\config.toml`，判定见 `super::location`），
//! 字段缺省、引擎损坏与旧格式迁移都在这里；字段定义在 `super::Config`。

use std::path::PathBuf;

use super::Config;

impl Config {
    /// 配置目录（ADR 0067）：优先 exe 同目录，不可写时回退 `%APPDATA%\airsnip`。
    pub fn config_dir() -> PathBuf {
        super::location::dir()
    }

    /// 配置文件路径。
    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.toml")
    }

    /// 加载配置：文件缺失或解析失败时回退默认值（SYS-5）。
    pub fn load() -> Self {
        // 便携模式首次启动：把旧 `%APPDATA%` 配置原样复制过来（保留旧文件，ADR 0067）
        if super::location::source() == super::location::Source::Portable {
            let old = super::location::appdata_dir().join("config.toml");
            super::location::migrate_legacy(&Self::config_path(), &old);
        }
        let text = std::fs::read_to_string(Self::config_path()).unwrap_or_default();
        let mut cfg = Self::parse_with_migrations(&text);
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

    /// 解析配置文本并做纯字段迁移（不碰磁盘，便于单测）：
    /// - 缺文件 / 空串 / 解析失败 → 默认配置；
    /// - 旧配置只有 `auto_check_update = bool` 时折算为三档 `update_mode`（ADR 0061）。
    pub(crate) fn parse_with_migrations(text: &str) -> Self {
        if text.trim().is_empty() {
            return Config::default();
        }
        let Ok(raw) = toml::from_str::<toml::Value>(text) else {
            return Config::default();
        };
        let has_mode = raw.get("update_mode").is_some();
        let legacy = raw.get("auto_check_update").and_then(|v| v.as_bool());
        // 单字段容错：某个字段类型不对时不要把整份配置打成默认值（ADR 0047 的教训）；
        // 这里先按整体解析，失败时退回默认，只保留能确认的旧 `auto_check_update`。
        let parsed = toml::from_str::<Config>(text);
        let mut cfg = match parsed {
            Ok(c) => c,
            Err(_) => {
                let mut d = Config::default();
                if !has_mode && let Some(legacy) = legacy {
                    d.update_mode = crate::settings::UpdateMode::from_legacy(legacy);
                    d.auto_check_update = legacy;
                }
                return d;
            }
        };
        if !has_mode && let Some(legacy) = legacy {
            cfg.update_mode = crate::settings::UpdateMode::from_legacy(legacy);
            cfg.auto_check_update = legacy;
        }
        cfg
    }

    /// 保存配置：自动创建目录，写入失败静默忽略。
    pub fn save(&self) {
        let text = toml::to_string_pretty(self).unwrap_or_default();
        let _ = std::fs::create_dir_all(Self::config_dir());
        let _ = std::fs::write(Self::config_path(), text);
    }
}
