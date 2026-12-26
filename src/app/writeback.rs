// SPDX-License-Identifier: GPL-3.0-only
//! 覆盖层结束后的运行时偏好写回（SYS-5）：把覆盖层线程改过的一次性记忆回写配置，
//! 有变化才落盘。从 `wndproc` 拆出（`WM_OVERLAY_DONE` 的配置汇总职责）。

use super::App;

/// 取出覆盖层线程记录的运行时偏好并写入配置，有变化才落盘。
/// 覆盖：保存格式 / 目录（OUT-2）、色块与色块下标（EDT-7/19）、线型（EDT-18）、
/// 徽标形态（EDT-20）、取色格式（issue #255）、自动水印字号比例（issue #313）、
/// 文字默认样式（issue #320）。
pub(super) fn apply_overlay_done(app: &mut App) {
    let mut changed = false;
    if let Some(ext) = crate::output::recent::last_save_ext_take() {
        app.config.last_save_ext = Some(ext);
        changed = true;
    }
    if let Some(dir) = crate::output::recent::last_save_dir_take() {
        app.config.last_save_dir = Some(dir);
        changed = true;
    }
    if let Some(colors) = crate::editor::colors_take() {
        app.config.swatch_colors = colors;
        changed = true;
    }
    if let Some(i) = crate::editor::color_index_take() {
        app.config.color_index = i;
        changed = true;
    }
    if let Some(line) = crate::editor::line_take() {
        app.config.line_style = line;
        changed = true;
    }
    if let Some(mark) = crate::editor::badge_take() {
        app.config.badge_mark = mark;
        changed = true;
    }
    if let Some(f) = crate::overlay::picker::format_take() {
        app.config.picker_format = f;
        changed = true;
    }
    if let Some(r) = crate::settings::watermark::font_ratio_take() {
        app.config.watermark.font_ratio = r;
        changed = true;
    }
    if let Some(prefs) = crate::settings::text::prefs_take() {
        app.config.text = prefs;
        changed = true;
    }
    if changed {
        app.config.save();
    }
}
