// SPDX-License-Identifier: GPL-3.0-only
//! 粘滞列检测（LNG-5 的列方向对应物）：找出滚动时不动、且不是纯色的列区间。
//!
//! 页面滚了、这一列却逐行跟上一帧一模一样，就说明它是 `position: fixed` 的侧栏。
//! 遮掉后粘滞内容只在结果顶部出现一次，而不是每拼一段就重复一遍
//! （论坛的话题侧栏、时间轴、聊天窗的左右栏都是这个形态）。

/// 遮掉的列至少多宽（像素）：再窄就是噪点，不值得擦。
const MIN_STATIC_W: u32 = 8;

/// 检测「滚动时不动」的列（左右两侧的粘滞侧栏、滚动条）：返回（起列, 止列, 填充色）。
///
/// 与 `fixed_regions` 同思路，只是方向换成列。
///
/// **纯色列不遮**：白底正文里的白列、侧栏的空白边材在后面的段落里可能有真实内容
/// （宽图片、表格），遮了会误删。
///
/// `top` / `bottom` 为已确认的固定页眉/页脚高度，检测只在其间进行。
pub fn static_columns(prev: &[u8], new: &[u8], w: u32, h: u32, top: u32, bottom: u32) -> Vec<(u32, u32, [u8; 4])> {
    let stride = w as usize * 4;
    let y0 = top as usize;
    let y1 = h.saturating_sub(bottom) as usize;
    if w == 0 || y1 <= y0 || prev.len() < stride * h as usize || new.len() < stride * h as usize {
        return Vec::new();
    }
    let rows = (y1 - y0) as u32;
    // 允许极少量行变化（侧栏里的瞬时提示、光标），但不能多到把正文也算进来：
    // 真滚过的正文列是「逐行都不一样」，粘滞列是「一行都不变」，中间地带按噪声处理。
    let tol = (rows / 50).max(2);
    // 逐行扫描（缓存友好）：累计每列有多少行变了，并记住这列是否有颜色变化。
    // 「纯色列」不能遮 —— 白底正文里的白列、侧栏的空白边材都不该被当成粘滞内容，
    // 而且它们往往在后面的段落里才出现真实内容（图片、宽表格），遮了会误删。
    let mut changed = vec![0u32; w as usize];
    let mut varied = vec![false; w as usize];
    let mut seed = vec![[0u8; 4]; w as usize];
    for y in y0..y1 {
        let a = &prev[y * stride..(y + 1) * stride];
        let b = &new[y * stride..(y + 1) * stride];
        for (i, ch) in changed.iter_mut().enumerate() {
            let o = i * 4;
            if a[o..o + 4] != b[o..o + 4] {
                *ch += 1;
            }
            if !varied[i] {
                let px = [b[o], b[o + 1], b[o + 2], b[o + 3]];
                if y == y0 {
                    seed[i] = px;
                } else if px != seed[i] {
                    varied[i] = true;
                }
            }
        }
    }
    let mut out: Vec<(u32, u32)> = Vec::new();
    let mut run: Option<u32> = None;
    for (x, ch) in changed.iter().enumerate() {
        let x = x as u32;
        if *ch <= tol && varied[x as usize] {
            run.get_or_insert(x);
        } else if let Some(a) = run.take()
            && x - a >= MIN_STATIC_W
        {
            out.push((a, x));
        }
    }
    if let Some(a) = run
        && w - a >= MIN_STATIC_W
    {
        out.push((a, w));
    }
    // 遮得太多说明这页不是「侧栏 + 正文」结构（或检测不准），宁可不遮。
    let masked: u32 = out.iter().map(|(a, b)| b - a).sum();
    if masked * 2 > w {
        return Vec::new();
    }
    out.into_iter()
        .map(|(a, b)| (a, b, run_color(new, w, y0, y1, a, b)))
        .collect()
}

/// 该列区间的代表色（出现次数最多的颜色，最多跟踪 8 种）—— 用它填平，下面几屏才像
/// 「侧栏还在、只是空了」；颜色太杂（图片 / 渐变侧栏）时借右侧相邻列的像素。
fn run_color(data: &[u8], w: u32, y0: usize, y1: usize, a: u32, b: u32) -> [u8; 4] {
    const TRACK: usize = 8;
    let stride = w as usize * 4;
    let mut colors = [[0u8; 4]; TRACK];
    let mut counts = [0u32; TRACK];
    let mut n = 0usize;
    for y in y0..y1 {
        let row = &data[y * stride..(y + 1) * stride];
        for x in a..b {
            let o = x as usize * 4;
            let c = [row[o], row[o + 1], row[o + 2], row[o + 3]];
            match colors[..n].iter().position(|k| *k == c) {
                Some(i) => counts[i] += 1,
                None if n < TRACK => {
                    colors[n] = c;
                    counts[n] = 1;
                    n += 1;
                }
                None => return neighbor_color(data, w, y0, a, b),
            }
        }
    }
    if n == 0 {
        return neighbor_color(data, w, y0, a, b);
    }
    let mut best = 0;
    for i in 1..n {
        if counts[i] > counts[best] {
            best = i;
        }
    }
    colors[best]
}

fn neighbor_color(data: &[u8], w: u32, y: usize, a: u32, b: u32) -> [u8; 4] {
    let x = if b < w { b } else { a.saturating_sub(1) };
    let o = y * w as usize * 4 + x as usize * 4;
    match data.get(o..o + 4) {
        Some(px) => [px[0], px[1], px[2], px[3]],
        None => [0, 0, 0, 255],
    }
}
