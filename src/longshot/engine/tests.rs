// SPDX-License-Identifier: GPL-3.0-only
//! 拼接引擎单测：帧流、固定页眉页脚、粘滞列、撤销与缩略图。

use super::*;

fn params() -> Params {
    Params {
        min_ratio: 0.6,
        min_fixed: 8,
    }
}

/// 带 GIF 头像的论坛帖子页（issue #196 场景）：每个帖子左上角一块头像，
/// 头像区域每帧都在变（GIF 动画），帖子沿页面向下重复出现。
/// 返回（页面像素, 按帧号生成视口帧的闭包参数）。
fn forum_page(w: u32, total: u32) -> Vec<u8> {
    let mut data = vec![0u8; (w * total * 4) as usize];
    for y in 0..total {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            // 正文：逐行可区分（文字行）
            data[o] = (y & 0xff) as u8;
            data[o + 1] = ((y >> 8) & 0xff) as u8;
            data[o + 2] = ((x * 3 + y * 7) & 0xff) as u8;
            data[o + 3] = 255;
        }
    }
    data
}

/// 取视口帧并把「头像块」按帧号改写（模拟 GIF 每一帧都不同）。
fn forum_frame(page: &[u8], w: u32, y0: u32, h: u32, frame_no: u32) -> Vec<u8> {
    let stride = w as usize * 4;
    let mut out = page[y0 as usize * stride..(y0 + h) as usize * stride].to_vec();
    // 每 50 行一个帖子，帖子顶部 16 行 x [4, 40) 是头像；头像按帧号翻色。
    for y in 0..h {
        let global = y0 + y;
        if global % 50 >= 16 {
            continue;
        }
        for x in 4..40 {
            let o = (y as usize * w as usize + x as usize) * 4;
            out[o] = ((x * 11 + frame_no * 37) & 0xff) as u8;
            out[o + 1] = ((y * 13 + frame_no * 53) & 0xff) as u8;
        }
    }
    out
}

/// 滚动穿过一堆动画头像（issue #196）：只要头像只占行内少数分段，就不该妨碍定位。
#[test]
fn canvas_scrolls_through_animated_avatars() {
    let w = 200u32;
    let view_h = 100u32;
    let step = 70u32; // 重叠 30 行（≥ 内容区 1/5）
    let page = forum_page(w, 700);
    let mut c = Canvas::new(w, params(), 30000);
    c.seed(&forum_frame(&page, w, 0, view_h, 0));
    for k in 1..=6u32 {
        let f = forum_frame(&page, w, k * step, view_h, k);
        assert_eq!(
            c.push(&f, view_h),
            Step::Appended {
                offset: step as i32,
                rows: step
            },
            "第 {k} 次滚动应拼入 {step} 行（头像动画不应妨碍定位）"
        );
    }
    assert_eq!(c.height(), view_h + 6 * step);
}

/// 造完整页面：固定页眉 hdr 行 + 内容 total 行 + 固定页脚 ftr 行。
/// 行内容按全局行号着色，页眉/页脚用特殊色便于断言。
fn make_page(w: u32, hdr: u32, content: u32, ftr: u32) -> Vec<u8> {
    let h = hdr + content + ftr;
    let mut data = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let is_hdr = y < hdr;
        let is_ftr = y >= hdr + content;
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            if is_hdr {
                data[o] = 200;
                data[o + 1] = 201;
                data[o + 2] = (x * 5) as u8;
            } else if is_ftr {
                data[o] = 202;
                data[o + 1] = 203;
                data[o + 2] = (x * 7) as u8;
            } else {
                data[o] = (y & 0xff) as u8;
                data[o + 1] = ((y >> 8) & 0xff) as u8;
                data[o + 2] = (x * 3) as u8;
            }
            data[o + 3] = 255;
        }
    }
    data
}

/// 简化：把「视口内、页眉页脚固定的完整页面窗口」抽成页眉+内容窗口+页脚。
fn frame_simple(page: &[u8], w: u32, hdr: u32, ftr: u32, content_y0: u32, view_h: u32) -> Vec<u8> {
    let stride = w as usize * 4;
    let content_win = (view_h - hdr - ftr) as usize;
    let mut out = vec![0u8; (w * view_h) as usize * 4];
    // 页眉
    out[..hdr as usize * stride].copy_from_slice(&page[..hdr as usize * stride]);
    // 内容窗口
    let c_start = (hdr + content_y0) as usize * stride;
    let c_len = content_win * stride;
    out[hdr as usize * stride..(hdr as usize + content_win) * stride].copy_from_slice(&page[c_start..c_start + c_len]);
    // 页脚
    let f_start = (page.len() / stride - ftr as usize) * stride;
    out[(view_h - ftr) as usize * stride..].copy_from_slice(&page[f_start..]);
    out
}

#[test]
fn canvas_stitches_down_scroll_with_fixed_header_footer() {
    let w = 64u32;
    let hdr = 10u32;
    let ftr = 8u32;
    let content_total = 120u32;
    let view_h = hdr + 60 + ftr; // 内容视口 60 行
    let page = make_page(w, hdr, content_total, ftr);

    let mut c = Canvas::new(w, params(), 30000);
    // 首帧：内容窗口从 0 开始
    let f0 = frame_simple(&page, w, hdr, ftr, 0, view_h);
    c.seed(&f0);
    // 第二帧：内容下滚 10 行
    let f1 = frame_simple(&page, w, hdr, ftr, 10, view_h);
    let s1 = c.push(&f1, view_h);
    assert_eq!(s1, Step::Appended { offset: 10, rows: 10 });
    // 第三帧：再多滚 20 行
    let f2 = frame_simple(&page, w, hdr, ftr, 30, view_h);
    let s2 = c.push(&f2, view_h);
    assert_eq!(s2, Step::Appended { offset: 20, rows: 20 });

    // 最终高度 = 页眉 10 + 内容 90 + 页脚 8
    assert_eq!(c.height(), 10 + 60 + 30 + 8);
    let img = c.to_pixmap().expect("画布可转像素图");
    assert_eq!(img.height(), 10 + 60 + 30 + 8);
    // 分段比对：页眉 = 页面 0..10，内容 = 页面 10..100，页脚 = 页面末尾 130..138
    for y in 0..10 {
        let o = y as usize * w as usize * 4;
        assert_eq!(
            &img.data()[o..o + w as usize * 4],
            &page[o..o + w as usize * 4],
            "页眉第 {y} 行"
        );
    }
    for y in 10..100 {
        let o = y as usize * w as usize * 4;
        assert_eq!(
            &img.data()[o..o + w as usize * 4],
            &page[o..o + w as usize * 4],
            "内容第 {y} 行"
        );
    }
    for y in 0..8 {
        let o = (100 + y) as usize * w as usize * 4;
        let po = (130 + y) as usize * w as usize * 4;
        assert_eq!(
            &img.data()[o..o + w as usize * 4],
            &page[po..po + w as usize * 4],
            "页脚第 {y} 行"
        );
    }
}

#[test]
fn canvas_undo_removes_last_segment() {
    let w = 64u32;
    let hdr = 0u32;
    let ftr = 0u32;
    let content_total = 200u32;
    let view_h = 60u32;
    let page = make_page(w, hdr, content_total, ftr);

    let mut c = Canvas::new(w, params(), 30000);
    c.seed(&view(&page, w, 0, view_h));
    let s1 = c.push(&view(&page, w, 10, view_h), view_h);
    assert_eq!(s1, Step::Appended { offset: 10, rows: 10 });
    assert_eq!(c.height(), 70);
    assert!(c.undo_last());
    assert_eq!(c.height(), 60);
    // 无可撤销段时返回 false
    assert!(!c.undo_last());
}

#[test]
fn canvas_prepends_on_up_scroll() {
    let w = 64u32;
    let hdr = 0u32;
    let ftr = 0u32;
    let content_total = 200u32;
    let view_h = 60u32;
    let page = make_page(w, hdr, content_total, ftr);

    let mut c = Canvas::new(w, params(), 30000);
    // 起点在第 90 行；向上滚 10 行 → 内容窗口 [80,140)
    c.seed(&view(&page, w, 90, view_h));
    let s1 = c.push(&view(&page, w, 80, view_h), view_h);
    assert_eq!(s1, Step::Appended { offset: -10, rows: 10 });
    // 画布 = 上滚前移：起点 80，共 10 + 60 = 70 行
    assert_eq!(c.height(), 70);
    let img = c.to_pixmap().unwrap();
    for y in 0..img.height() {
        let o = y as usize * w as usize * 4;
        let po = (80 + y) as usize * w as usize * 4;
        assert_eq!(
            &img.data()[o..o + w as usize * 4],
            &page[po..po + w as usize * 4],
            "第 {y} 行"
        );
    }
}

#[test]
fn canvas_keeps_reference_frame_on_failure() {
    // 定位失败时 prev 不能换成失败帧，否则失败帧之前的内容永久丢掉（issue #196）。
    let w = 64u32;
    let view_h = 60u32;
    let page = make_page(w, 0, 200, 0);
    let mut c = Canvas::new(w, params(), 30000);
    c.seed(&view(&page, w, 0, view_h));
    // 第二帧与首帧相同：静止
    assert_eq!(c.push(&view(&page, w, 0, view_h), view_h), Step::Still);
    // 一帧彻底对不上的画面（模拟动画 / 模糊帧）
    let noise: Vec<u8> = (0..(w * view_h * 4) as usize).map(|i| (i * 37 % 251) as u8).collect();
    assert_eq!(c.push(&noise, view_h), Step::Failed);
    assert_eq!(c.height(), 60, "失败不应改变画布");
    // 下一帧真滚了 10 行：还能接在首帧后面
    assert_eq!(
        c.push(&view(&page, w, 10, view_h), view_h),
        Step::Appended { offset: 10, rows: 10 }
    );
    assert_eq!(c.height(), 70);
}

#[test]
fn canvas_detects_fixed_regions_on_first_real_scroll() {
    // 第二帧往往还没滚动（两帧相同），页眉/页脚必须留到首次真实滚动时检测。
    let w = 64u32;
    let hdr = 10u32;
    let ftr = 8u32;
    let content_total = 120u32;
    let view_h = hdr + 60 + ftr;
    let page = make_page(w, hdr, content_total, ftr);
    let mut c = Canvas::new(w, params(), 30000);
    let f0 = frame_simple(&page, w, hdr, ftr, 0, view_h);
    c.seed(&f0);
    assert_eq!(c.push(&f0, view_h), Step::Still, "未滚动时应静止");
    assert_eq!(
        c.push(&frame_simple(&page, w, hdr, ftr, 10, view_h), view_h),
        Step::Appended { offset: 10, rows: 10 }
    );
    // 页眉/页脚已拆出画布：10 + 60 + 10 + 8
    assert_eq!(c.height(), 10 + 60 + 10 + 8);
    let img = c.to_pixmap().expect("画布可转像素图");
    let stride = w as usize * 4;
    for y in 0..10 {
        let o = y * stride;
        assert_eq!(&img.data()[o..o + stride], &page[o..o + stride], "页眉第 {y} 行");
    }
}

/// 左侧粘滞侧栏（论坛话题页、聊天窗左右栏）：只应出现在结果顶部一次，
/// 后面拼入的段落里要填平，不能每拼一段就重复一遍侧栏。
#[test]
fn canvas_blanks_sticky_sidebar_in_later_segments() {
    let w = 200u32;
    let rail = 40u32;
    let view_h = 100u32;
    let step = 70u32;
    let page = make_page(w, 0, 500, 0);
    let frame = |off: u32| -> Vec<u8> {
        let mut f = view(&page, w, off, view_h);
        // 侧栏：背景 [90,91,92]，每 8 行有一块「文字」
        for y in 0..view_h {
            for x in 0..rail {
                let o = ((y * w + x) * 4) as usize;
                let text = y % 8 == 0 && (10..25).contains(&x);
                let v = if text { 20 } else { 90 };
                f[o] = v;
                f[o + 1] = v + 1;
                f[o + 2] = v + 2;
                f[o + 3] = 255;
            }
        }
        f
    };
    let mut c = Canvas::new(w, params(), 30000);
    c.seed(&frame(0));
    for k in 1..=3u32 {
        assert_eq!(
            c.push(&frame(k * step), view_h),
            Step::Appended {
                offset: step as i32,
                rows: step
            },
            "第 {k} 次滚动"
        );
    }
    let img = c.to_pixmap().expect("画布可转像素图");
    let stride = w as usize * 4;
    // 顶部一屏保留侧栏（含文字：x=15 处是文字色）
    assert_eq!(&img.data()[15 * 4..15 * 4 + 3], &[20, 21, 22], "顶部应保留侧栏文字");
    // 拼入的行：侧栏列被填成侧栏自己的背景色，不再出现文字
    for y in view_h..(view_h + 3 * step) {
        let row = &img.data()[y as usize * stride..(y as usize + 1) * stride];
        for x in 0..rail as usize {
            assert_eq!(
                &row[x * 4..x * 4 + 3],
                &[90, 91, 92],
                "第 {y} 行第 {x} 列应是侧栏背景色"
            );
        }
    }
}

/// 页面的主内容区拼完后（左侧无粘滞侧栏）不受遮罩影响。
#[test]
fn canvas_keeps_full_width_when_nothing_is_sticky() {
    let w = 200u32;
    let view_h = 100u32;
    let page = make_page(w, 0, 300, 0);
    let mut c = Canvas::new(w, params(), 30000);
    c.seed(&view(&page, w, 0, view_h));
    assert_eq!(
        c.push(&view(&page, w, 70, view_h), view_h),
        Step::Appended { offset: 70, rows: 70 }
    );
    let img = c.to_pixmap().unwrap();
    let stride = w as usize * 4;
    // 拼入的第一行（画布 y=view_h）应对应页面第 100 行，逐像素一致
    let o = view_h as usize * stride;
    let p = 100usize * stride;
    assert_eq!(&img.data()[o..o + stride], &page[p..p + stride]);
}

#[test]
fn canvas_respects_height_limit() {
    let w = 64u32;
    let hdr = 0u32;
    let ftr = 0u32;
    let content_total = 200u32;
    let view_h = 60u32;
    let page = make_page(w, hdr, content_total, ftr);
    let mut c = Canvas::new(w, params(), 85); // 上限 85
    c.seed(&view(&page, w, 0, view_h));
    assert_eq!(
        c.push(&view(&page, w, 10, view_h), view_h),
        Step::Appended { offset: 10, rows: 10 }
    ); // 70
    assert_eq!(
        c.push(&view(&page, w, 20, view_h), view_h),
        Step::Appended { offset: 10, rows: 10 }
    ); // 80
    assert_eq!(c.push(&view(&page, w, 30, view_h), view_h), Step::Limit); // 90 > 85
    assert_eq!(c.height(), 80);
}

fn view(page: &[u8], w: u32, y0: u32, h: u32) -> Vec<u8> {
    let stride = w as usize * 4;
    page[y0 as usize * stride..(y0 + h) as usize * stride].to_vec()
}

/// 预览缩略图（LNG-3）：尺寸不超上限、保持长宽比、内容可区分。
#[test]
fn thumbnail_scales_within_bounds() {
    let w = 64u32;
    let view_h = 60u32;
    let page = make_page(w, 0, 200, 0);
    let mut c = Canvas::new(w, params(), 30000);
    c.seed(&view(&page, w, 0, view_h));
    // 每次滚 20 行（不超过内容区一半，locate 才能定位）
    c.push(&view(&page, w, 20, view_h), view_h);
    c.push(&view(&page, w, 40, view_h), view_h);
    assert_eq!(c.height(), 100);

    // 高度上限 90 → 按高度等比缩（64×100 → 57×90）
    let t = c.thumbnail(1000, 90).expect("可生成缩略图");
    assert!(t.width() <= 1000 && t.height() <= 90, "不得超出上限");
    assert_eq!(t.height(), 90, "应缩到高度上限");
    assert!(
        (t.width() as i32 - 57).abs() <= 1,
        "宽度应保持长宽比，实际 {}",
        t.width()
    );

    // 宽度受限时按宽度缩（64×100 → 16×25）
    let t2 = c.thumbnail(16, 1000).expect("可生成缩略图");
    assert_eq!((t2.width(), t2.height()), (16, 25), "应等比缩放到宽度上限");

    // 内容不透明（页面每行 alpha=255）
    assert_eq!(t.data()[3], 255, "缩略图像素应不透明");
}

/// 完全不相关的帧：用于模拟「画面在变但无法定位」（半透明窗口的实际现象）。
fn noise_frame(w: u32, h: u32, seed: u32) -> Vec<u8> {
    let mut v = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            let t = y * 31 + x * 17 + seed * 101;
            v[o] = (t & 0xff) as u8;
            v[o + 1] = ((t >> 3) & 0xff) as u8;
            v[o + 2] = (((t >> 5) ^ (y * 13)) & 0xff) as u8;
            v[o + 3] = 255;
        }
    }
    v
}

/// 连续「画面在变却定位失败」多拍 → 判定为抓帧问题（半透明窗口）；
/// 一旦真的拼入一段，提示状态要立刻复位。
#[test]
fn suspect_transparency_needs_repeated_failed_frames() {
    let (w, view_h) = (64u32, 40u32);
    let page = make_page(w, 0, 200, 0);
    let mut c = Canvas::new(w, params(), 30000);
    c.seed(&view(&page, w, 0, view_h));
    c.push(&view(&page, w, 0, view_h), view_h);
    assert!(!c.suspect_transparency(), "静止帧不应误报");

    for i in 0..4u32 {
        assert_eq!(c.push(&noise_frame(w, view_h, i), view_h), Step::Failed);
    }
    assert!(c.suspect_transparency(), "连续失败且画面在变应判为抓帧问题");

    // 恢复：能正常拼入一段后立刻清掉
    let mut c2 = Canvas::new(w, params(), 30000);
    c2.seed(&view(&page, w, 0, view_h));
    c2.push(&view(&page, w, 0, view_h), view_h);
    for i in 0..4u32 {
        c2.push(&noise_frame(w, view_h, i), view_h);
    }
    assert!(c2.suspect_transparency());
    assert!(matches!(
        c2.push(&view(&page, w, 20, view_h), view_h),
        Step::Appended { .. }
    ));
    assert!(!c2.suspect_transparency(), "成功拼入后应复位");
}
