// SPDX-License-Identifier: GPL-3.0-only
//! 通用页单列卡片版式的布局测试（UI 重设计 / ADR 0069）：四语 × 四缩放下标签放得进
//! 标签区、分组标题与行顺序符合设计稿、单列每行各占一个 y、整页落在固定窗口高内。

use std::sync::Arc;

use crate::i18n::{Key, Lang, SettingsKey as K};
use crate::render::text::{self, FontSpec};

use super::{Item, LIST_ROW_H, RowId, RowKind, Section, layout};

/// 通用页的标签（含动态文案的两态：双击动作 / 贴图位置），用于量宽守门。
fn general_labels(lang: Lang) -> Vec<&'static str> {
    [
        K::GeneralAutostart,
        K::GeneralConfirmCancel,
        K::GeneralLanguage,
        K::GeneralWindowSnap,
        K::GeneralControlSnap,
        K::GeneralColorPicker,
        K::GeneralKeyHints,
        K::GeneralDoubleClickCopy,
        K::GeneralDoubleClickPin,
        K::GeneralPinOriginal,
        K::GeneralPinCenter,
        K::GeneralOpenLogFolder,
        K::GeneralConfigPath,
    ]
    .into_iter()
    .map(|k| crate::i18n::text(lang, Key::Settings(k)))
    .collect()
}

/// 四语 × 四缩放：卡片里的标签都能放进「标签左内缘 → 控件区左缘」之间。
/// 通用页是整行卡片（行宽 = 内容区宽），比多列网格宽得多，但长语言（英文 / 日文）
/// 的动态双态文案仍需逐一量宽——溢出会直接压到右侧下拉或开关上。
#[test]
fn general_labels_fit_before_controls_for_every_language() {
    for lang in Lang::ALL {
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            let spec = FontSpec::from_parts(&Arc::from(lang.ui_family()), 16.0 * s, false, false);
            let l = layout(Section::General, s);
            let mut room: Option<f32> = None;
            for it in &l.items {
                let Item::Row(r) = it else { continue };
                if r.kind == RowKind::GroupTitle {
                    continue;
                }
                let avail = (r.control.x - (r.rect.x + r.label_pad)) as f32;
                // 配置路径宽行是「标签 + 路径撑满」的布局，不算标准标签区
                if r.id != RowId::ConfigPath {
                    room = Some(room.map_or(avail, |m: f32| m.min(avail)));
                }
            }
            let room = room.expect("通用页应有标准行");
            for label in general_labels(lang) {
                let (lw, _) = text::measure(label, &spec);
                assert!(
                    lw <= room,
                    "{lang:?} @{s}x：标签「{label}」量宽 {lw:.1} 超过标签区 {room:.1}"
                );
            }
        }
    }
}

/// 通用页布局（设计稿）：两个分组标题 + 单列行（每个开关 / 下拉各占一行，不再多列网格），
/// 分组顺序与行顺序符合设计稿，且总高落在固定窗口内。
#[test]
fn general_page_uses_single_column_cards() {
    let l = layout(Section::General, 1.0);
    let mut ids: Vec<RowId> = Vec::new();
    let mut ys: Vec<i32> = Vec::new();
    for it in &l.items {
        let Item::Row(r) = it else { continue };
        ids.push(r.id);
        if r.kind != RowKind::GroupTitle {
            ys.push(r.rect.y);
        }
    }
    assert_eq!(
        ids,
        vec![
            RowId::TitleGeneralStartup,
            RowId::Autostart,
            RowId::ConfirmCancel,
            RowId::Lang,
            RowId::TitleGeneralCapture,
            RowId::WindowSnap,
            RowId::ControlSnap,
            RowId::ColorPicker,
            RowId::KeyHints,
            RowId::DoubleClick,
            RowId::PinPosCenter,
            RowId::OpenLogFolder,
            RowId::ConfigPath,
        ],
        "通用页行顺序应与设计稿一致"
    );
    // 单列：每个内容行的 y 都不同（没有两行共用同一 y 的多列格子）
    let mut sorted = ys.clone();
    sorted.dedup();
    assert_eq!(sorted.len(), ys.len(), "单列卡片：每个内容行各占一个 y：{ys:?}");
    // 行高 == LIST_ROW_H
    for it in &l.items {
        if let Item::Row(r) = it
            && r.kind != RowKind::GroupTitle
        {
            assert_eq!(r.rect.h, LIST_ROW_H, "{:?} 行高应为 LIST_ROW_H", r.id);
        }
    }
    assert!(l.height <= super::H, "通用页不得撑高窗口");
}

/// 分组标题不能变成点击死角：两个标题行都是 GroupTitle，且 control / hover 为零尺寸。
#[test]
fn general_group_titles_are_display_only() {
    let l = layout(Section::General, 1.0);
    let mut titles = 0;
    for it in &l.items {
        let Item::Row(r) = it else { continue };
        if matches!(r.id, RowId::TitleGeneralStartup | RowId::TitleGeneralCapture) {
            titles += 1;
            assert_eq!(r.kind, RowKind::GroupTitle, "{:?} 应是 GroupTitle", r.id);
            assert!(!r.label.is_empty());
            assert_eq!((r.control.w, r.control.h), (0, 0), "{:?} 不应有控件区", r.id);
            assert_eq!((r.hover.w, r.hover.h), (0, 0), "{:?} 不应有悬停区", r.id);
        }
    }
    assert_eq!(titles, 2, "通用页应有两个分组标题");
}
