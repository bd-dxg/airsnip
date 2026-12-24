// SPDX-License-Identifier: GPL-3.0-only
//! 「保存」页路径模板与水印子页四角文本框的自绘单行输入框状态（OUT-2 / ADR 0041；issue #313）。
//!
//! 面板此前没有任何文本输入（ADR 0004 的「自绘界面」一路自绘），这里最小化实现：
//! 字符数组 + 光标下标，支持插入 / 退格 / 删除 / 左右 / Home / End / 粘贴 / IME 结果串。
//! **不做选中与鼠标定位光标**（路径模板通常只是改几个变量，输入完就走），
//! 点击输入框 = 光标置于末尾。绘制、可见区裁剪与 IME 锚点在 `draw` 子模块。

mod draw;

pub(super) use draw::{draw, sync_ime_pos};

use super::Panel;
use super::controls::RowId;

/// 输入框内的编辑态。
pub(crate) struct Editing {
    /// 正在编辑哪一行（保存页的文件名 / 水印子页四角文本框，issue #313）。
    row: RowId,
    chars: Vec<char>,
    caret: usize,
}

impl Editing {
    pub(super) fn new(row: RowId, text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        Self {
            row,
            caret: chars.len(),
            chars,
        }
    }

    pub(super) fn value(&self) -> String {
        self.chars.iter().collect()
    }

    pub(super) fn chars(&self) -> &[char] {
        &self.chars
    }

    pub(super) fn caret(&self) -> usize {
        self.caret
    }

    /// 正在编辑的行。
    pub(super) fn row(&self) -> RowId {
        self.row
    }

    /// 插入一段文本（粘贴 / IME 结果串）：换行与控制字符一律拒收（单行输入框）。
    pub(super) fn insert_str(&mut self, s: &str) {
        let add: Vec<char> = s.chars().filter(|c| !c.is_control()).collect();
        if add.is_empty() {
            return;
        }
        let tail = self.chars.split_off(self.caret);
        self.chars.extend(add);
        self.caret = self.chars.len();
        self.chars.extend(tail);
    }

    pub(super) fn backspace(&mut self) {
        if self.caret > 0 {
            self.caret -= 1;
            self.chars.remove(self.caret);
        }
    }

    pub(super) fn delete(&mut self) {
        if self.caret < self.chars.len() {
            self.chars.remove(self.caret);
        }
    }

    pub(super) fn left(&mut self) {
        self.caret = self.caret.saturating_sub(1);
    }

    pub(super) fn right(&mut self) {
        self.caret = (self.caret + 1).min(self.chars.len());
    }

    pub(super) fn home(&mut self) {
        self.caret = 0;
    }

    pub(super) fn end(&mut self) {
        self.caret = self.chars.len();
    }
}

/// 某一行输入框的当前文本（非编辑态展示与编辑初值共用）。
pub(super) fn text_of(panel: &Panel, row: RowId) -> String {
    match row {
        RowId::QuickName => super::savepage::file_name(panel),
        RowId::WaterTopLeft => panel.config.watermark.top_left.clone(),
        RowId::WaterTopRight => panel.config.watermark.top_right.clone(),
        RowId::WaterBottomLeft => panel.config.watermark.bottom_left.clone(),
        RowId::WaterBottomRight => panel.config.watermark.bottom_right.clone(),
        _ => String::new(),
    }
}

/// 把编辑结果写回工作副本：空文本 = 未配置 / 该角不挂。
fn write_back(panel: &mut Panel, row: RowId, text: String) {
    let next = if text.trim().is_empty() { String::new() } else { text };
    match row {
        RowId::QuickName => {
            let next = if next.is_empty() { None } else { Some(next) };
            if panel.config.quick_save.name != next {
                panel.config.quick_save.name = next;
                panel.config_dirty = true;
            }
        }
        RowId::WaterTopLeft | RowId::WaterTopRight | RowId::WaterBottomLeft | RowId::WaterBottomRight => {
            let corner = match row {
                RowId::WaterTopLeft => crate::editor::WaterCorner::TopLeft,
                RowId::WaterTopRight => crate::editor::WaterCorner::TopRight,
                RowId::WaterBottomLeft => crate::editor::WaterCorner::BottomLeft,
                _ => crate::editor::WaterCorner::BottomRight,
            };
            if panel.config.watermark.corner(corner) != next {
                panel.config.watermark.set_corner(corner, next);
                panel.config_dirty = true;
            }
        }
        _ => {}
    }
}

/// 开始编辑：取该行当前文本作为初值。
pub(super) fn begin(panel: &mut Panel, row: RowId) {
    let text = text_of(panel, row);
    panel.editing = Some(Editing::new(row, &text));
    sync_ime_pos(panel);
}

/// 结束编辑并写回工作副本。
pub(super) fn commit(panel: &mut Panel) {
    let Some(e) = panel.editing.take() else {
        return;
    };
    write_back(panel, e.row, e.value());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_moves_and_deletes_by_char() {
        let mut e = Editing::new(RowId::QuickName, "a中文");
        assert_eq!(e.caret(), 3, "光标应在末尾");
        e.left(); // 光标落在「中」「文」之间
        e.backspace(); // 删掉「中」
        assert_eq!(e.value(), "a文");
        assert_eq!(e.caret(), 1);
        e.delete(); // 删掉「文」
        assert_eq!(e.value(), "a");
        e.home();
        e.insert_str("x");
        assert_eq!(e.value(), "xa");
        e.end();
        assert_eq!(e.caret(), 2);
    }

    /// 粘贴 / IME 结果串里的换行与控制字符被拒收（单行输入框）。
    #[test]
    fn insert_str_drops_control_chars() {
        let mut e = Editing::new(RowId::QuickName, "");
        e.insert_str("D:\\shots\r\nx\u{7}");
        assert_eq!(e.value(), "D:\\shotsx");
    }
}
