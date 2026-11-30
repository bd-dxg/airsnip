// SPDX-License-Identifier: GPL-3.0-only
//! 脏区扩展（CAP-3 / EDT-23）：一次重绘最终上屏的区域，要在绘制前按三件事扩张——
//! 悬浮提示整条、选中对象的手柄、与它相交的对象完整包围盒，
//! 否则会出现「画进了 `display` 但没 `present_region`」的残缺 / 残影。
//!
//! 从 `selection/mod.rs` 拆出：加完水印旋转手柄后那边撞了单文件 300 行硬限。

use crate::render;

use super::super::geometry::{SelRect, expand_rect, intersect_rect, union_rect};
use super::super::objedit;

/// 对象包围框与控制柄的脏区外扩基准值（手柄画在包围盒之外）。
const HANDLE_PAD_BASE: f32 = 12.0;

impl super::super::Overlay {
    /// 二次确认提示整条画进 `display`，脏区若只切过它一部分，未呈现的像素会在后续上屏时被重复合成；
    /// 故与提示相交时把脏区扩到整条提示矩形（OUT-3 / issue #120）。
    pub(super) fn expand_for_hint(&self, r: SelRect) -> SelRect {
        let mut r = match &self.cancel_hint {
            Some(h) if intersect_rect(h.rect, r).is_some() => union_rect(Some(r), Some(h.rect)).unwrap_or(r),
            _ => r,
        };
        // 快速保存提示同理（ADR 0041）：只切过一部分会把残余像素留在屏上
        if let Some(t) = &self.quick.toast
            && intersect_rect(t.rect, r).is_some()
        {
            r = union_rect(Some(r), Some(t.rect)).unwrap_or(r);
        }
        r
    }

    /// 选中对象的手柄画在包围盒之外，脏区需一并覆盖（否则手柄残缺或残留）。
    pub(super) fn expand_for_selected(&self, r: SelRect) -> SelRect {
        let Some(obj) = self.selected_object() else {
            return r;
        };
        if !render::intersects(&obj.bounds(), (r.x, r.y, r.x + r.w, r.y + r.h)) {
            return r;
        }
        selected_handle_region(r, self.ui.px(HANDLE_PAD_BASE), objedit::rotate_grip_rect(obj, self.ui))
    }

    /// 把脏区扩展到与它相交的所有标注对象的完整包围盒：
    /// 保证被绘制的对象不会画到 `region` 之外，避免像素图与窗口显示不一致。
    pub(super) fn expand_for_objects(&self, r: SelRect) -> SelRect {
        let mut r = r;
        loop {
            let clip = (r.x, r.y, r.x + r.w, r.y + r.h);
            let mut changed = false;
            for obj in self.doc.objects().iter().chain(self.draft.iter()) {
                let bounds = obj.bounds();
                if render::intersects(&bounds, clip) {
                    let c = render::bounds_to_clip(&bounds);
                    let b = SelRect {
                        x: c.0,
                        y: c.1,
                        w: c.2 - c.0,
                        h: c.3 - c.1,
                    };
                    if let Some(u) = union_rect(Some(r), Some(b)) {
                        if u != r {
                            r = u;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                return r;
            }
        }
    }
}

/// 选中对象手柄所在的脏区：区域外扩 `pad`，水印再并上旋转手柄矩形（EDT-23）。
///
/// 旋转手柄站在框顶边外 `ROTATE_GRIP_BASE`(20px)，比 `pad`(12px) 更远：
/// 不并进来，它会**被画进 `display` 但不进脏区**，`present_region` 不会上传它——
/// 用户看到的就是「刚画完水印，旋转手柄不在」。
fn selected_handle_region(r: SelRect, pad: i32, grip: Option<SelRect>) -> SelRect {
    let r = expand_rect(r, pad);
    match grip {
        Some(g) => union_rect(Some(r), Some(g)).unwrap_or(r),
        None => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// EDT-23：水印旋转手柄站在框外 20px 以上，比通用手柄外扩量(12px)远——
    /// 脏区只外扩 12 的话手柄画得出来但上不了屏（用户反馈：新画的水印没有旋转手柄）。
    #[test]
    fn selected_dirty_region_includes_rotate_grip() {
        let obj = SelRect {
            x: 100,
            y: 100,
            w: 200,
            h: 100,
        };
        let grip = SelRect {
            x: 190,
            y: 62,
            w: 20,
            h: 50,
        };
        // 无手柄（普通对象）：只外扩 pad
        let plain = selected_handle_region(obj, 12, None);
        assert_eq!(plain, expand_rect(obj, 12));
        assert!(plain.y > grip.y, "不并手柄时够不到它：{plain:?}");
        // 有水印手柄：矩形必须盖到它
        let with_grip = selected_handle_region(obj, 12, Some(grip));
        assert!(
            with_grip.y <= grip.y && with_grip.x <= grip.x && with_grip.y + with_grip.h >= grip.y + grip.h,
            "旋转手柄必须进脏区：{with_grip:?} vs {grip:?}"
        );
    }
}
