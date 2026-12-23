// SPDX-License-Identifier: GPL-3.0-only
//! `Ctrl` + 拖动复制副本（issue #304 / ADR 0062）：拖出 `CLICK_SLOP` 后才克隆原对象，
//! 追加到对象列表末尾（最上层）并进入拖动状态；一次拖动 = 一步撤销。
//! 编号 / 徽标原样保留（不重新编号），水印不在可复制范围内（`pick::is_copyable`）。

use crate::editor::Document;
use crate::overlay::interaction::PendingCopy;

/// 克隆 `index` 处的对象并追加到列表末尾（最上层），返回（新索引，克隆时的原对象）。
/// 调用方负责 `doc.begin()` / `commit()`：复制拖动整段算一步撤销。
pub(super) fn append_copy(doc: &mut Document, index: usize) -> Option<(usize, crate::editor::Object)> {
    let orig = doc.objects().get(index).cloned()?;
    let new_index = doc.objects().len();
    doc.push(orig.clone());
    Some((new_index, orig))
}

impl super::super::Overlay {
    /// 拖出阈值：克隆原对象追加到最上层，选中副本并从按下点开始跟随鼠标拖动。
    /// `moved` 从一开始就是 true：副本已经进了文档，即使被选区边界夹住没位移也应可撤销。
    pub(in crate::overlay) fn begin_copy_drag(&mut self, p: PendingCopy, x: i32, y: i32, shift: bool) {
        self.doc.begin();
        let Some((index, orig)) = append_copy(&mut self.doc, p.index) else {
            // 索引已失效（撤销/重做后索引会变）：不留空历史快照
            self.doc.commit(false);
            return;
        };
        self.set_selected(Some(index));
        self.obj_drag = Some(super::ObjDrag {
            index,
            handle: super::ObjHandle::Move,
            frame: orig.bounds(),
            orig,
            px: p.x,
            py: p.y,
            moved: true,
        });
        // 副本立刻跟到当前鼠标位置（每帧从按下时的原对象重算，避免累加误差）
        self.drag_obj(x, y, shift);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Badge, Document, Kind, Object, Point, Style};

    fn rect_at(x: f32) -> Object {
        Object {
            kind: Kind::Rect {
                a: Point::new(x, 0.0),
                b: Point::new(x + 10.0, 10.0),
                radius: 0.0,
                filled: false,
            },
            style: Style::new([255, 0, 0, 255], 2.0),
        }
    }

    fn badge_obj(n: u32) -> Object {
        Object {
            kind: Kind::Number {
                center: Point::new(50.0, 50.0),
                tip: Point::new(60.0, 60.0),
                mark: Badge::Num(n),
                font_size: 20.0,
                radius: 14.0,
            },
            style: Style::new([0, 128, 255, 255], 3.0),
        }
    }

    /// 副本完整继承原对象（含编号 / 样式），追加到列表末尾（最上层），一次撤销即回到复制前。
    #[test]
    fn append_copy_keeps_number_on_top_and_undoes_in_one_step() {
        let mut doc = Document::new();
        doc.push(rect_at(0.0));
        doc.push(badge_obj(3));
        doc.begin();
        let (index, orig) = append_copy(&mut doc, 1).expect("索引有效应有副本");
        doc.commit(true);
        assert_eq!(index, 2, "副本应追加到最上层");
        assert_eq!(doc.objects().len(), 3);
        assert_eq!(doc.objects()[2], orig, "副本应完整继承原对象（含编号）");
        assert_eq!(doc.objects()[1], orig, "原对象应保持不变");
        assert!(doc.undo(), "复制应能一步撤销");
        assert_eq!(doc.objects().len(), 2, "撤销后副本消失、原对象还在");
        assert_eq!(doc.objects()[1], orig);
    }

    /// 索引已失效时不追加、不污染文档。
    #[test]
    fn append_copy_ignores_stale_index() {
        let mut doc = Document::new();
        doc.push(rect_at(0.0));
        assert!(append_copy(&mut doc, 9).is_none());
        assert_eq!(doc.objects().len(), 1);
    }
}
