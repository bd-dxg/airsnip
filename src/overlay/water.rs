// SPDX-License-Identifier: GPL-3.0-only
//! 水印运行时状态与动作（EDT-23 / ADR 0051）：内容类型、文字、图片路径、透明度、平铺。
//!
//! 状态跨截图记忆（主线程在 `WM_OVERLAY_DONE` 写回配置），**不进设置面板**：
//! 设置面板已无竖向余量，这些值与色块 / 线型 / 字号同属「上次怎么用就怎么用」的操作记忆。
//! 「有选中水印时切换即改该对象、一次撤销；没选中只影响下一次绘制」——与颜色 / 线型 / 徽标同一套语义。

use std::sync::Arc;

use crate::editor::{Kind, WaterContent, WaterKind};

use super::geometry::{expand_rect, union_rect};

/// 水印运行时偏好（一份对应配置里的 `[water]` 段）。
pub(in crate::overlay) struct WaterState {
    pub kind: WaterKind,
    pub text: String,
    pub image: Option<String>,
    pub alpha: f32,
    pub tile: bool,
}

impl WaterState {
    pub(in crate::overlay) fn from_prefs(p: crate::settings::WaterPrefs) -> Self {
        Self {
            kind: p.kind,
            text: p.text,
            image: p.image,
            alpha: p.alpha,
            tile: p.tile,
        }
    }

    pub(in crate::overlay) fn prefs(&self) -> crate::settings::WaterPrefs {
        crate::settings::WaterPrefs {
            kind: self.kind,
            text: self.text.clone(),
            image: self.image.clone(),
            alpha: self.alpha,
            tile: self.tile,
        }
    }

    /// 当前内容；图片模式但还没选到文件时返回 `None`（画不出来，也不该落一个空对象）。
    pub(in crate::overlay) fn content(&self, family: &Arc<str>, bold: bool, italic: bool) -> Option<WaterContent> {
        match self.kind {
            WaterKind::Text => Some(WaterContent::Text {
                text: Arc::from(self.text.as_str()),
                font_family: family.clone(),
                bold,
                italic,
            }),
            WaterKind::Image => self.image.as_ref().map(|p| WaterContent::Image {
                path: Arc::from(p.as_str()),
            }),
        }
    }
}

impl super::Overlay {
    /// 当前水印内容（套用当前字体设置，粗斜体与文本工具共用一套）。
    pub(super) fn water_content(&self) -> Option<WaterContent> {
        self.water.content(&self.font_family, self.bold, self.italic)
    }

    /// 切到水印工具：图片模式且还没有可用图片时**立刻弹选图**。
    /// 取消则退回文字模式——否则会停在一个「选了图片却永远画不出来」的状态。
    pub(super) fn prepare_watermark(&mut self) {
        if self.water.kind == WaterKind::Image && self.water.image.is_none() {
            self.water_pick_image();
        }
    }

    /// 选图 / 换图（第二行「换图…」与双击图片水印都走这里）。
    /// 选中的水印对象同步换图（与颜色 / 线型同为「有选中即改它」，一次撤销）。
    pub(super) fn water_pick_image(&mut self) -> bool {
        let Some(path) = crate::app::filedlg::pick_image_file(self.hwnd) else {
            // 取消：本来就没有图片时退回文字模式，避免停在画不出东西的状态
            if self.water.image.is_none() {
                self.water.kind = WaterKind::Text;
            }
            return false;
        };
        let p = path.to_string_lossy().to_string();
        self.water.image = Some(p.clone());
        self.water.kind = WaterKind::Image;
        let content = WaterContent::Image {
            path: Arc::from(p.as_str()),
        };
        self.edit_water_selected(|kind| set_content(kind, content));
        true
    }

    /// 第二行切换文字 / 图片（图片模式会先要一张图）。
    pub(super) fn set_water_kind(&mut self, kind: WaterKind) {
        if self.water.kind == kind {
            return;
        }
        self.water.kind = kind;
        if kind == WaterKind::Image && self.water.image.is_none() && !self.water_pick_image() {
            return;
        }
        // 有选中水印时同步换内容；文字为空就不动它（宁可保持原样，也不落一个看不见的空水印）
        if let Some(content) = self.water_content()
            && !matches!(&content, WaterContent::Text { text, .. } if text.is_empty())
        {
            self.edit_water_selected(|kind| set_content(kind, content));
        }
    }

    /// 第二行切换单个 / 平铺（平铺固定 45°，忽略对象角度）。
    pub(super) fn toggle_water_tile(&mut self) {
        self.water.tile = !self.water.tile;
        let tile = self.water.tile;
        self.edit_water_selected(|kind| {
            if let Kind::Watermark { tile: slot, .. } = kind
                && *slot != tile
            {
                *slot = tile;
                return true;
            }
            false
        });
    }

    /// 对选中的水印对象做一次修改（一次撤销 + 脏区重绘）。选中不是水印时返回 false。
    /// 闭包只调用一次，取 `FnOnce`：调用点可以把内容直接 move 进去，不用为「可能重试」而 clone。
    fn edit_water_selected(&mut self, f: impl FnOnce(&mut Kind) -> bool) -> bool {
        let Some(i) = self.selected else {
            return false;
        };
        if !matches!(self.doc.objects()[i].kind, Kind::Watermark { .. }) {
            return false;
        }
        let before = self.selected_clip();
        self.doc.begin();
        let changed = f(&mut self.doc.objects_mut()[i].kind);
        self.doc.commit(changed);
        if changed && let Some(d) = union_rect(before, self.selected_clip()) {
            // 旋转手柄画在框外，外扩要比普通对象大一些
            self.repaint(expand_rect(d, 12));
        }
        changed
    }
}

/// 换掉水印内容（只在 `Kind::Watermark` 上生效）。
fn set_content(kind: &mut Kind, content: WaterContent) -> bool {
    if let Kind::Watermark { content: slot, .. } = kind
        && **slot != content
    {
        *slot = Arc::new(content);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Point, WaterContent, WaterKind};

    fn state(kind: WaterKind, image: Option<&str>) -> WaterState {
        WaterState {
            kind,
            text: "内测版".into(),
            image: image.map(str::to_string),
            alpha: 0.4,
            tile: false,
        }
    }

    /// 文字模式总能给出内容；图片模式没有路径时必须返回 `None`（否则会落一个画不出来的空对象）。
    #[test]
    fn content_requires_image_path() {
        let family: Arc<str> = Arc::from("Microsoft YaHei UI");
        let text = state(WaterKind::Text, None).content(&family, false, false);
        assert!(matches!(text, Some(WaterContent::Text { .. })));
        assert!(state(WaterKind::Image, None).content(&family, false, false).is_none());
        assert!(
            state(WaterKind::Image, Some("a.png"))
                .content(&family, false, false)
                .is_some()
        );
    }

    /// 换内容只在拿到水印对象时生效，且内容相同时不算变化（不进撤销栈）。
    #[test]
    fn set_content_only_touches_watermark() {
        let mut kind = Kind::Watermark {
            a: Point::new(0.0, 0.0),
            b: Point::new(10.0, 10.0),
            angle: 0.0,
            alpha: 0.4,
            tile: false,
            content: Arc::new(WaterContent::Text {
                text: Arc::from("a"),
                font_family: Arc::from("f"),
                bold: false,
                italic: false,
            }),
        };
        let same = WaterContent::Text {
            text: Arc::from("a"),
            font_family: Arc::from("f"),
            bold: false,
            italic: false,
        };
        assert!(!set_content(&mut kind, same), "内容没变不应记一步撤销");
        let next = WaterContent::Image {
            path: Arc::from("b.png"),
        };
        assert!(set_content(&mut kind, next.clone()));
        let next2 = WaterContent::Image {
            path: Arc::from("b.png"),
        };
        assert!(!set_content(&mut kind, next2));

        let mut rect = Kind::Rect {
            a: Point::new(0.0, 0.0),
            b: Point::new(1.0, 1.0),
            radius: 0.0,
            filled: false,
        };
        assert!(!set_content(&mut rect, next), "非水印对象不应被改");
    }
}
