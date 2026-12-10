// SPDX-License-Identifier: GPL-3.0-only
//! 条带拼接单测：多种滚动场景、固定区域、粘滞列。

use super::*;

/// 逐帧字节接口（测试用）：内部先把两帧算成签名。
fn locate(prev: &[u8], new: &[u8], w: u32, h: u32, fixed_top: u32, fixed_bottom: u32, params: &Params) -> Match {
    let (p, n) = (Signs::new(prev, w, h), Signs::new(new, w, h));
    super::locate(&p, &n, h, fixed_top, fixed_bottom, params)
}

fn fixed_regions(prev: &[u8], new: &[u8], w: u32, h: u32, params: &Params) -> (u32, u32) {
    let (p, n) = (Signs::new(prev, w, h), Signs::new(new, w, h));
    super::fixed_regions(&p, &n, h, params)
}

/// 造一页：每行按行号着色（R=低8位、G=高8位、B=横向渐变保证行内变化），行间可区分。
fn make_page(w: u32, page_h: u32) -> Vec<u8> {
    let mut data = vec![0u8; (w * page_h * 4) as usize];
    for y in 0..page_h {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            data[o] = (y & 0xff) as u8;
            data[o + 1] = ((y >> 8) & 0xff) as u8;
            data[o + 2] = ((y * 7 + x * 13) & 0xff) as u8;
            data[o + 3] = 255;
        }
    }
    data
}

/// 截取页面的视口窗口 [y0, y0+h)。
fn viewport(page: &[u8], w: u32, y0: u32, h: u32) -> Vec<u8> {
    let stride = w as usize * 4;
    page[y0 as usize * stride..(y0 + h) as usize * stride].to_vec()
}

fn params() -> Params {
    Params {
        min_ratio: 0.6,
        min_fixed: 8,
    }
}

#[test]
fn locate_down_scroll_finds_offset() {
    let w = 64;
    let h = 60u32;
    let page = make_page(w, 400);
    let prev = viewport(&page, w, 0, h);
    let new = viewport(&page, w, 10, h);
    let m = locate(&prev, &new, w, h, 0, 0, &params());
    assert!(m.confident);
    assert_eq!(m.offset, 10);
    // 新增内容为 new 底部 [50,60) = page[60..70)
    assert_eq!(m.start, 50);
    assert_eq!(m.end, 60);
}

#[test]
fn locate_up_scroll_finds_offset() {
    let w = 64;
    let h = 60u32;
    let page = make_page(w, 400);
    let prev = viewport(&page, w, 60, h);
    let new = viewport(&page, w, 50, h);
    let m = locate(&prev, &new, w, h, 0, 0, &params());
    assert!(m.confident);
    assert_eq!(m.offset, -10);
    // 新增内容为 new 顶部 [0,10) = page[50..60)
    assert_eq!(m.start, 0);
    assert_eq!(m.end, 10);
}

#[test]
fn locate_no_move_returns_zero() {
    let w = 64;
    let h = 60u32;
    let page = make_page(w, 200);
    let f = viewport(&page, w, 20, h);
    let m = locate(&f, &f, w, h, 0, 0, &params());
    assert!(m.confident);
    assert_eq!(m.offset, 0);
    assert_eq!(m.start, h);
    assert_eq!(m.end, h);
}

/// 纯色画面（全帧同样）：没有「有信息量行」，仍应判定为静止而不是失败。
#[test]
fn locate_uniform_page_is_still() {
    let (w, h) = (64u32, 60u32);
    let f = vec![240u8; (w * h * 4) as usize];
    let m = locate(&f, &f, w, h, 0, 0, &params());
    assert!(m.confident, "纯色画面不该报定位失败");
    assert_eq!(m.offset, 0);
}

/// 局部动画（issue #157）：行的一部分在变、外加整行横幅动画，定位仍应成功。
#[test]
fn locate_tolerates_animated_region() {
    let (w, h) = (64u32, 100u32);
    let page = make_page(w, 500);
    let prev = viewport(&page, w, 0, h);
    let mut new = viewport(&page, w, 15, h);
    // 行 20..70 的左侧 8..32 列在变（只影响 3/8 的分段）
    for y in 20..70u32 {
        for x in 8..32u32 {
            let o = ((y * w + x) * 4) as usize;
            new[o] ^= 0x55;
            new[o + 1] ^= 0x33;
        }
    }
    // 再加 10 行整行都在变（模拟横幅动画）
    for y in 80..90u32 {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            new[o] ^= 0x77;
        }
    }
    let m = locate(&prev, &new, w, h, 0, 0, &params());
    assert!(m.confident, "局部动画不应导致定位失败");
    assert_eq!(m.offset, 15);
}

/// 滚动快一些（超过内容区一半、但仍在 1/5 重叠区内）也要能定位。
#[test]
fn locate_allows_fast_scroll() {
    let (w, h) = (64u32, 100u32);
    let page = make_page(w, 500);
    let prev = viewport(&page, w, 0, h);
    let new = viewport(&page, w, 70, h);
    let m = locate(&prev, &new, w, h, 0, 0, &params());
    assert!(m.confident);
    assert_eq!(m.offset, 70);
}

/// 大面积背景的页面（论坛帖 / 白底文档）真实滚动了，不能因为「s=0 得分低」
/// 而走「空白页」兼底分支被判成静止（issue #196 实测原因）。
#[test]
fn locate_scrolls_page_with_large_blank_background() {
    let (w, h) = (64u32, 120u32);
    let page_h = 400u32;
    // 每 4 行 = 3 行纯白背景 + 1 行「文字」，行内容按索引区分
    let mut page = vec![250u8; (w * page_h * 4) as usize];
    for y in (3..page_h).step_by(4) {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            page[o] = (y & 0xff) as u8;
            page[o + 1] = ((y >> 8) & 0xff) as u8;
            page[o + 2] = (x * 9) as u8;
        }
    }
    let prev = viewport(&page, w, 0, h);
    // 向下滚 60 行（4 的倍数，背景行仍能对齐）
    let new = viewport(&page, w, 60, h);
    let m = locate(&prev, &new, w, h, 0, 0, &params());
    assert!(m.confident, "大面积背景页面的真实滚动不应判失败");
    assert_eq!(m.offset, 60, "应找出真实位移，而不是判「没动」");
}

/// 粘滞侧栏：页面滚了、左侧几列却逐行没变（且有字）→ 应被识别为可遮掉的静态列。
#[test]
fn static_columns_finds_sticky_sidebar() {
    let (w, h) = (64u32, 100u32);
    let page = make_page(w, 260);
    let rail = 16u32;
    let frame = |off: u32| -> Vec<u8> {
        let mut f = viewport(&page, w, off, h);
        for y in 0..h {
            for x in 0..rail {
                let o = ((y * w + x) * 4) as usize;
                // 背景 + 隔几行一行「文字」，模拟侧栏的菜单项
                let v = if y % 10 == 0 && (2..12).contains(&x) { 20 } else { 200 };
                f[o] = v;
                f[o + 1] = v;
                f[o + 2] = v;
                f[o + 3] = 255;
            }
        }
        f
    };
    let masks = static_columns(&frame(0), &frame(60), w, h, 0, 0);
    assert_eq!(masks.len(), 1, "应只识别出一段粘滞列，实际 {masks:?}");
    assert_eq!((masks[0].0, masks[0].1), (2, 12), "只遮有文字的列");
}

/// 纯色列（白底正文里的白列、侧栏空白边材）不遮：后面段落里可能有真实内容。
#[test]
fn static_columns_ignores_uniform_columns() {
    let (w, h) = (64u32, 100u32);
    let page = make_page(w, 260);
    let frame = |off: u32| -> Vec<u8> {
        let mut f = viewport(&page, w, off, h);
        for y in 0..h {
            for x in 0..16u32 {
                let o = ((y * w + x) * 4) as usize;
                f[o] = 200;
                f[o + 1] = 200;
                f[o + 2] = 200;
                f[o + 3] = 255;
            }
        }
        f
    };
    assert!(
        static_columns(&frame(0), &frame(60), w, h, 0, 0).is_empty(),
        "纯色列不该被当成粘滞内容"
    );
}

/// 完全静止的一对帧（根本没滚）：不能把整屏当成「静态列」遮掉。
#[test]
fn static_columns_ignores_unscrolled_pair() {
    let (w, h) = (64u32, 100u32);
    let page = make_page(w, 140);
    let f = viewport(&page, w, 0, h);
    assert!(static_columns(&f, &f, w, h, 0, 0).is_empty(), "整帧没变时不应遮任何列");
}

#[test]
fn fixed_regions_detects_header_footer() {
    let w = 64;
    let h = 80u32;
    // 页面：10 行固定页眉(值=900)、60 行内容、10 行固定页脚(值=901)
    let mut page = vec![0u8; (w * h * 4) as usize];
    for y in 0..10 {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            page[o] = 200;
            page[o + 1] = 201;
            page[o + 2] = (x * 5) as u8;
            page[o + 3] = 255;
        }
    }
    for y in 10..70 {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            page[o] = (y) as u8;
            page[o + 1] = (y >> 8) as u8;
            page[o + 2] = (x * 3) as u8;
            page[o + 3] = 255;
        }
    }
    for y in 70..80 {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            page[o] = 202;
            page[o + 1] = 203;
            page[o + 2] = (x * 7) as u8;
            page[o + 3] = 255;
        }
    }
    // 第二帧整体下移 5 行（但页眉/页脚保留在原位）
    let mut frame2 = page.clone();
    for y in 10..70 {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            frame2[o] = (y + 5) as u8;
            frame2[o + 1] = ((y + 5) >> 8) as u8;
            frame2[o + 2] = (x * 3) as u8;
            frame2[o + 3] = 255;
        }
    }
    let (t, b) = fixed_regions(&page, &frame2, w, h, &params());
    assert_eq!(t, 10);
    assert_eq!(b, 10);
}

/// 页眉里有一小块动画（logo 旋转）：不应因此认为页眉不固定。
#[test]
fn fixed_regions_tolerates_header_animation() {
    let w = 64;
    let h = 80u32;
    let hdr = 10u32;
    // 帧内容：页眉恒定（行内横向渐变）、内容行按「内容行号」着色。
    let frame = |shift: u32| -> Vec<u8> {
        let mut data = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let o = ((y * w + x) * 4) as usize;
                if y < hdr {
                    data[o] = 200;
                    data[o + 1] = 201;
                    data[o + 2] = (x * 5) as u8;
                } else {
                    let g = y - hdr + shift;
                    data[o] = (g & 0xff) as u8;
                    data[o + 1] = (g >> 8) as u8;
                    data[o + 2] = ((x * 3 + g * 7) & 0xff) as u8;
                }
                data[o + 3] = 255;
            }
        }
        data
    };
    let frame1 = frame(0);
    let mut frame2 = frame(5);
    // 页眉（行 0..10）左侧一小块在变：只影响 1 个分段
    for y in 2..8u32 {
        for x in 0..8u32 {
            let o = ((y * w + x) * 4) as usize;
            frame2[o] ^= 0xFF;
        }
    }
    let (t, _) = fixed_regions(&frame1, &frame2, w, h, &params());
    assert_eq!(t, hdr, "页眉里的小动画不应让页眉检测失效");
}
