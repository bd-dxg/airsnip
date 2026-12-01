// SPDX-License-Identifier: GPL-3.0-only
//! 水印运行时状态与动作（EDT-23 / ADR 0051）：内容类型、文字、图片路径、透明度、平铺。
//!
//! 状态跨截图记忆（主线程在 `WM_OVERLAY_DONE` 写回配置），**不进设置面板**：
//! 设置面板已无竖向余量，这些值与色块 / 线型 / 字号同属「上次怎么用就怎么用」的操作记忆。
//! 「有选中水印时切换即改该对象、一次撤销；没选中只影响下一次绘制」——与颜色 / 线型 / 徽标同一套语义。

use std::sync::Arc;

use crate::editor::{Kind, WaterContent, WaterKind};

use super::geometry::{expand_rect, union_rect};

/// 水印运行时偏好（**不再跨截图记忆**：不做 `[water]` 配置段，每次启动都是下面这套初始值）。
pub(in crate::overlay) struct WaterState {
    pub kind: WaterKind,
    pub image: Option<String>,
    pub alpha: f32,
    pub tile: bool,
    /// 字号系数（默认 1.0：单个 = 框高 × 0.8，平铺 = 框高/5 × 0.8）。
    pub tune: f32,
    /// 平铺间距系数。
    pub gap: f32,
}

impl Default for WaterState {
    fn default() -> Self {
        Self {
            kind: WaterKind::Text,
            image: None,
            alpha: crate::editor::DEFAULT_ALPHA,
            tile: false,
            tune: crate::editor::water::DEFAULT_TUNE,
            gap: crate::editor::water::TILE_GAP,
        }
    }
}

impl WaterState {
    /// 当前内容；图片模式但还没选到文件时返回 `None`（画不出来，也不该落一个空对象）。
    pub(in crate::overlay) fn content(&self, family: &Arc<str>, bold: bool, italic: bool) -> Option<WaterContent> {
        match self.kind {
            WaterKind::Text => Some(WaterContent::Text {
                // 内容永远从空开始（新建不预填，见 `overlay::water_edit`），
                // 草稿阶段本来也不画字，真正的文字由输入态提交时写进对象。
                text: Arc::from(""),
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
    /// 水印第二行的目标状态：(内容类型, 是否平铺, 透明度, 间距)。
    /// 选中水印对象时以**对象为准**，否则用运行时默认值——滑杆与分段按钮都读它；
    /// 不这样的话选一个 30% 的旧水印时，第二行会显示默认的 40%，拖动也会从那里跳过去。
    pub(super) fn water_row(&self) -> (WaterKind, bool, f32, f32) {
        match self.selected_object().map(|o| &o.kind) {
            Some(Kind::Watermark {
                alpha,
                tile,
                gap,
                content,
                ..
            }) => {
                let kind = match content.as_ref() {
                    WaterContent::Text { .. } => WaterKind::Text,
                    WaterContent::Image { .. } => WaterKind::Image,
                };
                (kind, *tile, *alpha, *gap)
            }
            _ => (self.water.kind, self.water.tile, self.water.alpha, self.water.gap),
        }
    }

    /// 当前水印内容（套用当前字体设置，粗斜体与文本工具共用一套）。
    pub(super) fn water_content(&self) -> Option<WaterContent> {
        self.water.content(&self.font_family, self.bold, self.italic)
    }

    /// 切到水印工具：图片模式且还没有可用图片时**立刻弹选图**。
    /// 取消则退回文字模式——否则会停在一个「选了图片却永远画不出来」的状态。
    pub(super) fn prepare_watermark(&mut self) {
        if self.water.kind == WaterKind::Image && self.water.image.is_none() {
            self.water_pick_image(false);
        }
    }

    /// 选图 / 换图。`apply_to_selected` = true 时同时换掉**选中的**水印对象（第二行
    /// 「换图…」与双击图片水印）；= false 时只准备「下次新建用的图」（切到水印工具、
    /// 切换内容类型时弹框），**绝不动已放好的对象**——否则点一下「图片」就把刚放的
    /// 文字水印悄悄换掉了（用户反馈「文字和图片水印不能共存」）。
    pub(super) fn water_pick_image(&mut self, apply_to_selected: bool) -> bool {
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
        if !apply_to_selected {
            return true;
        }
        let content = WaterContent::Image {
            path: Arc::from(p.as_str()),
        };
        self.edit_water_selected(|kind| set_content(kind, content));
        true
    }

    /// 第二行切换文字 / 图片（图片模式会先要一张图）。
    /// 「点当前项不做事」的比较读 `water_row`（选中水印时以**对象**为准）：
    /// 拿运行时默认值比会在两者不一致时把点击吞掉。
    pub(super) fn set_water_kind(&mut self, kind: WaterKind) {
        if self.water_row().0 == kind {
            return;
        }
        // 正在输入水印文字时先落字：否则切到图片后输入框还在，继续打字提交又变回文字
        if self.text_edit.is_some() {
            self.commit_text();
        }
        self.water.kind = kind;
        if kind == WaterKind::Image && self.water.image.is_none() && !self.water_pick_image(false) {
            return;
        }
        // 换内容类型**只决定下次新建用什么**，绝不动已放好的水印对象：换类型等于换内容，
        // 悄悄覆盖用户刚放的水印正是「文字和图片不能共存」的来源（用户反馈）。
        // 想改某个对象的内容走第二行「换图…」（图片）或双击（文字）。
        // 清掉选中让第二行立刻跟随点击（否则高亮停在原类型上，像没反应）；
        // `set_selected` 自带 `refresh_toolbar` 与按 `dirty_pad` 重绘选区，不要另写一份。
        self.set_selected(None);
    }

    /// 第二行切换单个 / 平铺（平铺默认 45°，忽略对象角度）。
    /// **切到平铺 = 盖满整个选区**（与新建同一口径，`water::tile_box`）：
    /// 不这样做的话，「新画的平铺 → 整片」与「已有的单个水印再点平铺 → 还是那个小框」
    /// 会是两种结果，正是用户反馈的困惑。切回单个保留当前框（可再拖手柄改）。
    /// 参数是**目标值**（不是取反）：第二行显示的是选中对象的值，用取反会在两边不一致时点反。
    pub(super) fn set_water_tile(&mut self, tile: bool) {
        if self.water_row().1 == tile {
            return;
        }
        self.water.tile = tile;
        let sel = self.selection.map(|s| (s.x, s.y, s.w, s.h));
        self.edit_water_selected(|kind| {
            let Kind::Watermark { a, b, tile: slot, .. } = kind else {
                return false;
            };
            let mut changed = false;
            if *slot != tile {
                *slot = tile;
                changed = true;
            }
            if let Some((na, nb)) = tile.then(|| crate::editor::water::tile_box(sel)) {
                if *a != na || *b != nb {
                    *a = na;
                    *b = nb;
                    changed = true;
                }
            }
            changed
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
            image: image.map(str::to_string),
            alpha: 0.4,
            tile: false,
            tune: crate::editor::water::DEFAULT_TUNE,
            gap: crate::editor::water::TILE_GAP,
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
            tune: crate::editor::water::DEFAULT_TUNE,
            gap: crate::editor::water::TILE_GAP,
            shift: Point::new(0.0, 0.0),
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
