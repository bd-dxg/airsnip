// SPDX-License-Identifier: GPL-3.0-only
//! `buttons` 的几何与文案宽度测试（从 `buttons.rs` 拆出，保持单文件 ≤300 行）。

use super::*;
use crate::settings::panel::controls::{Item, RowKind, Section, layout};

/// 固定文案的按钮不能被更新状态盖掉（回归：快捷键页「恢复默认」曾显示成「已是最新」）。
#[test]
fn fixed_buttons_keep_their_text() {
    let mut seen = Vec::new();
    for sec in Section::ALL {
        for item in layout(sec, 1.0).items {
            let Item::Row(r) = item else { continue };
            if r.kind != RowKind::Button {
                continue;
            }
            let text = button_state(&r).0;
            match r.id {
                RowId::ResetKeys => assert_eq!(text, "全部恢复默认", "快捷键页按钮文案错位"),
                RowId::SaveOpenFolder => assert_eq!(text, "打开文件夹"),
                RowId::OpenLogFolder => assert_eq!(text, "打开日志文件夹"),
                RowId::VarHelp => assert_eq!(text, "变量说明"),
                // 「版本更新」随状态变，允许是任何非空文案
                _ => assert!(!text.is_empty(), "{:?} 按钮文案为空", r.id),
            }
            seen.push(r.id);
        }
    }
    assert!(seen.contains(&RowId::ResetKeys), "快捷键页应有「全部恢复默认」按钮");
    assert!(seen.contains(&RowId::SaveOpenFolder), "保存页应有「打开文件夹」按钮");
    assert!(seen.contains(&RowId::OpenLogFolder), "通用页应有「打开日志文件夹」按钮");
}

/// 按钮矩形不占满行（否则会出现「按钮外一点就触发」）：右对齐、比行矮、比控件区窄。
#[test]
fn button_rect_stays_inside_control() {
    // 标准行的控件区：260 宽 × 46 高，起点在行右侧
    let c = SelRect {
        x: 400,
        y: 0,
        w: 260,
        h: 46,
    };
    let r = btn_geom(c, 60.0, 1.0);
    assert_eq!(r.x + r.w, c.x + c.w, "按钮应与控件区右对齐");
    assert!(r.x > c.x, "按钮左缘不应贴到控件区左缘：{r:?}");
    assert!(r.h < c.h, "按钮应比行矮：{r:?}");
    // 文案极长时钳到控件区宽度（仍不越出控件区、更不占满整行）
    let wide = btn_geom(c, 999.0, 1.0);
    assert_eq!(wide.w, c.w);
    assert_eq!(wide.x + wide.w, c.x + c.w);
    // 高 DPI 下同样成立（控件区几何也跟着缩放）
    let hi_c = SelRect {
        x: 800,
        y: 0,
        w: 520,
        h: 92,
    };
    let hi = btn_geom(hi_c, 120.0, 2.0);
    assert_eq!(hi.x + hi.w, hi_c.x + hi_c.w);
    assert!(hi.x > hi_c.x && hi.h < hi_c.h);
}

/// 各状态的按钮文案在 100% 缩放下都能装进控件区（按钮左缘不会越过标签区）。
#[test]
fn button_text_fits_control_width() {
    let phases = [
        state::Phase::Idle,
        state::Phase::Checking,
        state::Phase::UpToDate,
        state::Phase::Available {
            version: "0.7.0".into(),
        },
        state::Phase::Downloading {
            version: "0.7.0".into(),
            percent: 100,
        },
        state::Phase::Installing {
            version: "0.7.0".into(),
        },
        state::Phase::Failed("x".into()),
    ];
    // 控件区宽 260 - 左右 padding 32（与 draw_button 的 pad 一致）
    let limit = 260.0 - 32.0;
    for ph in phases {
        let (text, _) = state::button(&ph);
        let (w, _) = dwrite::measure(&text, &dwrite::FontSpec::new(15.0));
        assert!(w <= limit, "{ph:?} 按钮文案过宽：{w} > {limit}");
    }
}

/// 「关于」行反馈按钮文案（SYS-8）也要能装进控件区，不能把版本文字挤掉。
#[test]
fn about_button_fits_control_width() {
    let c = SelRect {
        x: 400,
        y: 0,
        w: 260,
        h: 46,
    };
    let (tw, _) = dwrite::measure(about_btn_text(), &dwrite::FontSpec::new(15.0));
    let r = btn_geom(c, tw, 1.0);
    assert!(r.x > c.x && r.x + r.w <= c.x + c.w, "{r:?}");
    // 版本文字右对齐到按钮左缘前仍应留得下：`v0.12.0 · GPL-3.0`
    let (vw, _) = dwrite::measure("v0.12.0 · GPL-3.0", &dwrite::FontSpec::new(16.0));
    let left_after_text = r.x as f32 - 12.0 - vw;
    assert!(left_after_text > c.x as f32, "版本文字会越过控件区左缘");
}

/// 测试包关于行（ADR 0065）的版本文字也不能压到左侧标签：按真实面板布局四语各量一遍。
#[test]
fn about_test_build_text_fits() {
    use crate::i18n::{Key, Lang, SettingsKey};
    let lay = layout(Section::About, 1.0);
    let row = lay
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Row(r) => Some(r),
            _ => None,
        })
        .find(|r| r.id == RowId::About)
        .expect("关于页应有 About 行");
    let (tw, _) = dwrite::measure(about_btn_text(), &dwrite::FontSpec::new(15.0));
    let btn = btn_geom(row.control, tw, 1.0);
    let (lw, _) = dwrite::measure(row.label, &dwrite::FontSpec::new(16.0));
    let min_left = row.rect.x as f32 + row.label_pad as f32 + lw + 16.0;
    for lang in Lang::ALL {
        let text = crate::i18n::fill(
            crate::i18n::text(lang, Key::Settings(SettingsKey::AboutTestBuild)),
            &[("version", "1.2.3"), ("tag", "issue313"), ("expire", "2026-01-03")],
        );
        let (vw, _) = dwrite::measure(&text, &dwrite::FontSpec::new(16.0));
        let left = btn.x as f32 - 12.0 - vw;
        assert!(
            left > min_left,
            "{lang:?} 测试包版本文字会压到标签（{text}）：left={left} min={min_left}"
        );
    }
}
