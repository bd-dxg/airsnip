// SPDX-License-Identifier: GPL-3.0-only
//! 配置单测：旧配置迁移与字段缺省。

use super::*;

/// 本批次最重要的一条回归：旧配置里的 `language = "zh-CN"` 与新版本写入的未知语言
/// **都不能让 `toml::from_str` 失败**——一旦失败，`Config::load` 的 `unwrap_or_default()`
/// 会把用户的热键 / 保存路径 / 工具栏隐藏项一起重置回默认值。
#[test]
fn legacy_language_does_not_reset_other_settings() {
    for raw in ["zh-CN", "zh-TW", "ko", ""] {
        let text = format!("language = \"{raw}\"\nauto_check_update = false\nlongshot_max_height = 12345\n");
        let cfg: Config = toml::from_str(&text).expect("旧 / 未知语言值不应解析失败");
        assert!(!cfg.auto_check_update, "{raw}：其它字段不应被语言字段拖累重置");
        assert_eq!(cfg.longshot_max_height, 12345, "{raw}");
    }
    // 旧写法落到简体中文（而不是「跟随系统」：当时的界面就是中文）
    let cfg: Config = toml::from_str("language = \"zh-CN\"").unwrap();
    assert_eq!(cfg.language, LangPref::ZhHans);
}

/// 缺字段时语言默认「跟随系统」。
#[test]
fn missing_language_defaults_to_auto() {
    let cfg: Config = toml::from_str("theme = \"dark\"").unwrap();
    assert_eq!(cfg.language, LangPref::Auto);
}

/// 更新模式（SYS-7 / ADR 0061，issue #282）：默认后台静默更新（用户确认）；旧 `auto_check_update`
/// 由 `Config::load` 折算为三档（老用户不静默）；新字段反序列化容错（未知值回落默认），写盘不再输出旧字段。
#[test]
fn update_mode_defaults_and_legacy_migration() {
    // 默认：后台静默更新
    assert_eq!(Config::default().update_mode, UpdateMode::Silent);
    // 新字段往返
    for m in UpdateMode::ALL {
        let cfg = Config {
            update_mode: m,
            ..Default::default()
        };
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert!(!text.contains("auto_check_update"), "旧字段不应再写盘：{text}");
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.update_mode, m, "往返失真：{m:?}");
        assert_eq!(UpdateMode::from_config(m.key()), m);
    }
    // 容错：未知值不报错，回落默认（Silent）
    let cfg: Config = toml::from_str("update_mode = \"future-mode\"").unwrap();
    assert_eq!(cfg.update_mode, UpdateMode::Silent);
    // 旧 bool → 三档
    assert_eq!(UpdateMode::from_legacy(true), UpdateMode::Notify);
    assert_eq!(UpdateMode::from_legacy(false), UpdateMode::Off);
    // 经 `parse_with_migrations`（即 `Config::load` 的纯逻辑部分）：旧配置折算三档
    let legacy_on = Config::parse_with_migrations("auto_check_update = true\nlongshot_max_height = 12345\n");
    assert_eq!(legacy_on.update_mode, UpdateMode::Notify);
    assert_eq!(legacy_on.longshot_max_height, 12345, "其它设置不受迁移影响");
    let legacy_off = Config::parse_with_migrations("auto_check_update = false\n");
    assert_eq!(legacy_off.update_mode, UpdateMode::Off);
    // 已有新字段时旧字段不得覆盖它
    let both = Config::parse_with_migrations("auto_check_update = false\nupdate_mode = \"silent\"\n");
    assert_eq!(both.update_mode, UpdateMode::Silent);
    // 空 / 损坏文本回落默认
    assert_eq!(Config::parse_with_migrations("").update_mode, UpdateMode::Silent);
    assert_eq!(
        Config::parse_with_migrations("not = [valid").update_mode,
        UpdateMode::Silent
    );
    // 模式语义
    assert!(!UpdateMode::Off.checks());
    assert!(UpdateMode::Notify.checks() && !UpdateMode::Notify.is_silent());
    assert!(UpdateMode::Silent.checks() && UpdateMode::Silent.is_silent());
}

/// 旧配置（共享 modifiers）能正确迁移到各键独立修饰键。
#[test]
fn legacy_shared_modifiers_migrate() {
    let old = "[hotkey]\nscreenshot_key = 0x70\npin_key = 0x72\nmodifiers = 1\n";
    let cfg: Config = toml::from_str(old).unwrap();
    let (mut h, _) = (cfg.hotkey.clone(), ());
    assert_eq!(h.legacy_modifiers, 1, "旧 modifiers 应读入遗留字段");
    assert_eq!(h.screenshot_modifiers, 0);
    // 模拟 load() 的迁移逻辑
    if h.legacy_modifiers != 0 && h.screenshot_modifiers == 0 && h.pin_modifiers == 0 {
        h.screenshot_modifiers = h.legacy_modifiers;
        h.pin_modifiers = h.legacy_modifiers;
    }
    assert_eq!(h.screenshot_modifiers, 1);
    assert_eq!(h.pin_modifiers, 1);
}

/// 新格式各键独立修饰键，互不干扰。
#[test]
fn per_key_modifiers_roundtrip() {
    let cfg = Config {
        hotkey: HotkeyConfig {
            screenshot_key: 0x41,
            screenshot_modifiers: 1, // Alt
            pin_key: 0x72,
            pin_modifiers: 4, // Shift
            ..Default::default()
        },
        ..Default::default()
    };
    let text = toml::to_string_pretty(&cfg).unwrap();
    let back: Config = toml::from_str(&text).unwrap();
    assert_eq!(back.hotkey.screenshot_modifiers, 1);
    assert_eq!(back.hotkey.pin_modifiers, 4);
    assert!(!text.contains("legacy_modifiers"), "遗留字段不应写入配置：{text}");
}

/// 再次截图键（issue #118）：默认 Shift+F1；旧配置缺字段时回退默认值，新值能往返。
#[test]
fn recapture_key_defaults_and_roundtrip() {
    let d = HotkeyConfig::default();
    assert_eq!(d.recapture_key, 0x70, "默认再次截图键应为 F1");
    assert_eq!(d.recapture_modifiers, 1 << 2, "默认应带 Shift（= Shift+F1）");
    assert_ne!(
        (d.screenshot_key, d.screenshot_modifiers),
        (d.recapture_key, d.recapture_modifiers),
        "默认值不应与截图热键撞成同一个组合"
    );

    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert_eq!(old.hotkey.recapture_modifiers, 1 << 2, "旧配置应回退默认修饰键");

    let cfg = Config {
        hotkey: HotkeyConfig {
            recapture_key: 0x71, // F2
            recapture_modifiers: 0,
            ..Default::default()
        },
        ..Default::default()
    };
    let back: Config = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
    assert_eq!((back.hotkey.recapture_key, back.hotkey.recapture_modifiers), (0x71, 0));
}

/// 命名模板（OUT-2）：旧配置缺字段时回退默认值，新值能往返。
#[test]
fn name_style_roundtrip_and_defaults() {
    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert_eq!(old.name_style, NameStyle::DateTime, "旧配置应回退默认命名模板");
    assert_eq!(old.last_save_ext, None, "旧配置无上次格式记录");

    let cfg = Config {
        name_style: NameStyle::Date,
        ..Default::default()
    };
    let back: Config = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
    assert_eq!(back.name_style, NameStyle::Date);
    assert_eq!(back.name_style.title(), "仅日期");
}

/// 长截图键（M5）：默认 S；旧配置缺字段时回退默认值，新值能往返。
#[test]
fn longshot_key_defaults_and_roundtrip() {
    assert_eq!(HotkeyConfig::default().longshot_key, 0x53, "默认长截图键应为 S");
    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert_eq!(old.hotkey.longshot_key, 0x53, "旧配置应回退默认长截图键");

    let cfg = Config {
        hotkey: HotkeyConfig {
            longshot_key: 0x4C, // L
            ..Default::default()
        },
        ..Default::default()
    };
    let back: Config = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
    assert_eq!(back.hotkey.longshot_key, 0x4C);
}

/// 快速选区键（ADR 0040）：旧配置缺字段时回退 F / R，新值能往返。
#[test]
fn quick_select_keys_defaults_and_roundtrip() {
    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert_eq!(old.hotkey.fullscreen_key, 0x46, "旧配置应回退全屏键 F");
    assert_eq!(old.hotkey.last_area_key, 0x52, "旧配置应回退上次区域键 R");

    let cfg = Config {
        hotkey: HotkeyConfig {
            fullscreen_key: 0x47, // G
            last_area_key: crate::settings::UNBOUND,
            ..Default::default()
        },
        ..Default::default()
    };
    let back: Config = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
    assert_eq!(back.hotkey.fullscreen_key, 0x47);
    assert_eq!(
        back.hotkey.last_area_key,
        crate::settings::UNBOUND,
        "清空后应保持未绑定"
    );
}

/// 上次保存目录（OUT-2）：旧配置缺字段回退 None，新值能往返。
#[test]
fn last_save_dir_roundtrip() {
    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert_eq!(old.last_save_dir, None, "旧配置应无上次保存目录");

    let cfg = Config {
        last_save_dir: Some(r"D:\shots".to_string()),
        ..Default::default()
    };
    let back: Config = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
    assert_eq!(back.last_save_dir.as_deref(), Some(r"D:\shots"));
}

/// 界面缩放（CAP-5）：旧配置回退自动，固定倍率能往返。
#[test]
fn ui_scale_defaults_and_roundtrip() {
    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert_eq!(old.ui_scale, UiScale::Auto, "旧配置应回退自动缩放");
    assert_eq!(UiScale::Auto.factor(), None, "自动模式不固定倍率");
    assert_eq!(UiScale::P150.factor(), Some(1.5));

    let cfg = Config {
        ui_scale: UiScale::P175,
        ..Default::default()
    };
    let back: Config = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
    assert_eq!(back.ui_scale, UiScale::P175);
    // 每个选项都有标签与（Auto 之外的）倍率
    for m in UiScale::ALL {
        assert!(!m.title().is_empty());
        if m != UiScale::Auto {
            assert!(m.factor().is_some(), "{m:?} 应有固定倍率");
        }
    }
}

/// 连按两次退出（OUT-3，issue #120）：旧配置缺字段回退开启（保持 ADR 0027 行为），关闭能往返。
#[test]
fn confirm_cancel_defaults_and_roundtrip() {
    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert!(old.confirm_cancel, "旧配置应默认开启取消确认");

    let cfg = Config {
        confirm_cancel: false,
        ..Default::default()
    };
    let back: Config = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
    assert!(!back.confirm_cancel);
}

/// 双击选区空白的动作（ADR 0036）：旧配置回退为复制；新值用稳定短值写入并可往返。
#[test]
fn double_click_action_defaults_and_roundtrip() {
    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert_eq!(
        old.double_click_action,
        DoubleClickAction::Copy,
        "旧配置应回退为双击复制"
    );

    let cfg = Config {
        double_click_action: DoubleClickAction::Pin,
        ..Default::default()
    };
    let text = toml::to_string_pretty(&cfg).unwrap();
    assert!(
        text.contains("double_click_action = \"pin\""),
        "配置里应写稳定短值：{text}"
    );
    let back: Config = toml::from_str(&text).unwrap();
    assert_eq!(back.double_click_action, DoubleClickAction::Pin);
}

/// 窗口吸附（CAP-6 / ADR 0037，issue #62）：旧配置回退开启，关闭能往返。
#[test]
fn window_snap_defaults_and_roundtrip() {
    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert!(old.window_snap, "旧配置应默认开启窗口吸附");

    let cfg = Config {
        window_snap: false,
        ..Default::default()
    };
    let back: Config = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
    assert!(!back.window_snap);
}

/// 控件级捕捉（CAP-6 二级 / ADR 0039）：旧配置回退开启，关闭能往返。
#[test]
fn control_snap_defaults_and_roundtrip() {
    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert!(old.control_snap, "旧配置应默认开启控件级捕捉");

    let cfg = Config {
        control_snap: false,
        ..Default::default()
    };
    let back: Config = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
    assert!(!back.control_snap);
}

/// 色块颜色（EDT-7 / EDT-19）：默认红 / 橙黄；旧 5 项迁移到 2 项，新值能往返。
#[test]
fn swatch_colors_defaults_and_roundtrip() {
    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert_eq!(old.swatch_colors, crate::editor::DEFAULT_COLORS, "旧配置应回退预设色");

    // 旧格式（5 个纯色：白 / 红 / 橙 / 绿 / 蓝）→ 取红、橙黄
    let legacy: Config = toml::from_str(
        "swatch_colors = [[255,255,255,255],[229,57,53,255],[251,140,0,255],[67,160,71,255],[30,136,229,255]]\n",
    )
    .unwrap();
    assert_eq!(legacy.swatch_colors[0], [229, 57, 53, 255], "迁移应保留红");
    assert_eq!(legacy.swatch_colors[1], [251, 140, 0, 255], "迁移应保留橙黄");

    let mut colors = crate::editor::DEFAULT_COLORS;
    colors[1] = [142, 36, 170, 255];
    let cfg = Config {
        swatch_colors: colors,
        ..Default::default()
    };
    let text = toml::to_string_pretty(&cfg).unwrap();
    let back: Config = toml::from_str(&text).unwrap();
    assert_eq!(back.swatch_colors, colors);
}

/// 上次选中的色块（EDT-19）：默认 0（红）；旧配置缺字段回退 0；新值能往返。
#[test]
fn color_index_defaults_and_roundtrip() {
    assert_eq!(Config::default().color_index, 0);
    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert_eq!(old.color_index, 0, "旧配置应回退第一个色块");

    let cfg = Config {
        color_index: crate::editor::GRADIENT_SWATCH,
        ..Default::default()
    };
    let back: Config = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
    assert_eq!(back.color_index, crate::editor::GRADIENT_SWATCH);
}

/// 线型（EDT-18）：默认实线；旧配置（缺字段）回退实线；新值能往返。
#[test]
fn line_style_defaults_and_roundtrip() {
    assert_eq!(Config::default().line_style, crate::editor::LineStyle::Solid);

    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert_eq!(old.line_style, crate::editor::LineStyle::Solid, "旧配置应回退实线");

    let cfg = Config {
        line_style: crate::editor::LineStyle::DashDot,
        ..Default::default()
    };
    let text = toml::to_string_pretty(&cfg).unwrap();
    let back: Config = toml::from_str(&text).unwrap();
    assert_eq!(back.line_style, crate::editor::LineStyle::DashDot);
    // 配置值是稳定的小写串（改名等于改配置格式，ADR 0042）
    assert!(text.contains("line_style = \"dash_dot\""), "{text}");
}

/// 取色格式（issue #255）：默认 HEX；旧配置（缺字段）回退 HEX；新值能往返。
/// 这是「批量取色不必每次重切」那一条的配置侧守门。
#[test]
fn picker_format_defaults_and_roundtrip() {
    use crate::overlay::picker::Format;
    assert_eq!(Config::default().picker_format, Format::Hex);

    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert_eq!(old.picker_format, Format::Hex, "旧配置应回退 HEX");

    let cfg = Config {
        picker_format: Format::Rgb,
        ..Default::default()
    };
    let text = toml::to_string_pretty(&cfg).unwrap();
    let back: Config = toml::from_str(&text).unwrap();
    assert_eq!(back.picker_format, Format::Rgb);
    // 稳定小写串（改名等于改配置格式）
    assert!(text.contains("picker_format = \"rgb\""), "{text}");
}

/// 首屏快捷键提示（ADR 0057 / issue #271）：旧配置回退开启，关闭能往返。
#[test]
fn key_hints_defaults_and_roundtrip() {
    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert!(old.key_hints, "旧配置应默认开启首屏快捷键提示");

    let cfg = Config {
        key_hints: false,
        ..Default::default()
    };
    let back: Config = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
    assert!(!back.key_hints);
}

/// 屏幕吸色开关（issue #281）：默认开；旧配置缺字段时也回退开；关闭能往返。
#[test]
fn color_picker_defaults_and_roundtrip() {
    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert!(old.color_picker, "旧配置应默认开启取色器（发版后才不显得像行为变了）");

    let cfg = Config {
        color_picker: false,
        ..Default::default()
    };
    let back: Config = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
    assert!(!back.color_picker);
}

/// 文字默认样式（issue #320）：默认值；旧配置缺 [text] 回退默认；新值能往返。
#[test]
fn text_prefs_defaults_and_roundtrip() {
    let d = TextPrefs::default();
    assert_eq!(d.font_family, crate::editor::DEFAULT_FONT_FAMILY);
    assert_eq!(d.font_size, crate::editor::DEFAULT_FONT_SIZE);
    assert!(!d.bold && !d.italic && !d.stroke);

    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert_eq!(old.text, TextPrefs::default(), "旧配置缺 [text] 应回退默认");

    let cfg = Config {
        text: TextPrefs {
            font_family: "SimSun".into(),
            font_size: 42.0,
            bold: true,
            italic: true,
            stroke: true,
        },
        ..Default::default()
    };
    let text = toml::to_string_pretty(&cfg).unwrap();
    let back: Config = toml::from_str(&text).unwrap();
    assert_eq!(back.text, cfg.text);
    assert!(text.contains("[text]"), "{text}");
    assert!(text.contains("stroke = true"), "{text}");
}

/// 文字默认样式容错（ADR 0047）：单个字段非法只回落该字段，字号超界夹取，整段非法整段回退。
#[test]
fn text_prefs_tolerate_bad_fields() {
    let cfg: Config = toml::from_str("[text]\nfont_size = \"big\"\nstroke = \"yes\"\nitalic = true\n").unwrap();
    assert_eq!(
        cfg.text.font_size,
        crate::editor::DEFAULT_FONT_SIZE,
        "非数字字号回退默认"
    );
    assert!(!cfg.text.stroke, "非布尔描边回退关");
    assert!(cfg.text.italic, "合法字段保留");

    let cfg: Config = toml::from_str("[text]\nfont_size = 500.0\nfont_family = \"  \"\n").unwrap();
    assert_eq!(cfg.text.font_size, crate::editor::FONT_SIZE_RANGE.1, "超界夹取");
    assert_eq!(
        cfg.text.font_family,
        crate::editor::DEFAULT_FONT_FAMILY,
        "空字体名回退默认"
    );

    let cfg: Config = toml::from_str("[text]\nfont_size = nan\n").unwrap();
    assert_eq!(
        cfg.text.font_size,
        crate::editor::DEFAULT_FONT_SIZE,
        "非有限字号回退默认"
    );

    let cfg: Config = toml::from_str("text = \"oops\"\nlongshot_max_height = 12345\n").unwrap();
    assert_eq!(cfg.text, TextPrefs::default(), "整段类型不对时回退默认");
    assert_eq!(cfg.longshot_max_height, 12345, "其它配置不受影响");
}

/// 文字默认样式静态槽：写入后能取出，取出即清空（issue #320）。
#[test]
fn text_prefs_memory_roundtrip() {
    use crate::settings::text::{prefs_store, prefs_take};
    let _ = prefs_take();
    assert_eq!(prefs_take(), None);
    let p = TextPrefs {
        font_family: "SimSun".into(),
        font_size: 30.0,
        bold: true,
        italic: false,
        stroke: true,
    };
    prefs_store(p.clone());
    assert_eq!(prefs_take(), Some(p));
    assert_eq!(prefs_take(), None);
}

/// 徽标形态（EDT-20）：默认自动编号；旧配置（缺字段）回退编号；新值能往返。
#[test]
fn badge_mark_defaults_and_roundtrip() {
    assert_eq!(Config::default().badge_mark, crate::editor::BadgeMark::Num);

    let old: Config = toml::from_str("[hotkey]\nscreenshot_key = 0x70\n").unwrap();
    assert_eq!(old.badge_mark, crate::editor::BadgeMark::Num, "旧配置应回退自动编号");

    let cfg = Config {
        badge_mark: crate::editor::BadgeMark::Cross,
        ..Default::default()
    };
    let text = toml::to_string_pretty(&cfg).unwrap();
    let back: Config = toml::from_str(&text).unwrap();
    assert_eq!(back.badge_mark, crate::editor::BadgeMark::Cross);
    assert!(text.contains("badge_mark = \"cross\""), "{text}");
}
