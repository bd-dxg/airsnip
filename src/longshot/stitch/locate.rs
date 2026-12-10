// SPDX-License-Identifier: GPL-3.0-only
//! 条带定位（LNG-4/LNG-10）：在两帧间求纵向像素偏移，定位重叠区。
//!
//! 术语：`offset` > 0 = 内容上移（向下滚动，LNG-2）；< 0 = 内容下移（向上滚动）。
//! 固定页眉/页脚（LNG-5）由调用方跨帧检测后传入，定位时从模板与新增区间中排除。
//!
//! 计分只数「与上一行不同」的有信息量行（空白 / 纯色行不灌水）；
//! 所有候选位移都算分取最高（平手取更小位移），不再「第一个达标就停」。

use super::sig::{RowSig, Signs, info_prefix, sig_match};

/// 候选位移至少要有这么多「有信息量行」参与计分，否则不可信。
const MIN_INFO_ROWS: u32 = 6;
/// 分数差在此范围内视为平手，平手取更小位移（更保守）。
const TIE_EPS: f32 = 0.02;

/// 条带匹配参数。
#[derive(Debug, Clone, Copy)]
pub struct Params {
    /// 判定「重叠区一致」的最低得分（有信息量行中匹配的占比，0.0~1.0）。
    pub min_ratio: f32,
    /// 固定页眉 / 页脚的最小高度（像素），低于此值不认定为固定区域。
    pub min_fixed: u32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            min_ratio: 0.6,
            min_fixed: 8,
        }
    }
}

/// 拼接结果。
#[derive(Debug, Clone, Copy)]
pub struct Match {
    /// 新帧相对上一帧的滚动像素数：>0 内容上移（向下滚动），<0 内容下移（向上滚动），0 无位移。
    pub offset: i32,
    /// 新帧中应拼入画布的行区间 `[start, end)`（全天坐标，已排除固定区域与重叠部分）。
    pub start: u32,
    /// 行区间结束（不含）。
    pub end: u32,
    /// 定位是否可信（匹配行占比达标）。
    pub confident: bool,
}

/// 在两帧间定位滚动偏移：对 `s=0` 与两个方向的所有候选位移计分，取得分最高者
/// （分数平手取更小位移）。
///
/// 相比「第一个达标就停」，局部动画只会拉低所有候选的分数，不会让真实位移落选；
/// 只给有信息量行计分，又避免大片空白把错误位移顶上来。
///
/// `fixed_top` / `fixed_bottom` 为已确认的固定页眉/页脚高度，匹配只在内容区进行。
pub fn locate(prev: &Signs, new: &Signs, h: u32, fixed_top: u32, fixed_bottom: u32, params: &Params) -> Match {
    let (ps, ns): (&[RowSig], &[RowSig]) = (&prev.sigs, &new.sigs);
    // 帧尺寸对不上（未 seed / 尺寸变了）：不做定位，交给调用方当作失败。
    if ps.len() < h as usize || ns.len() < h as usize {
        return no_match(h);
    }
    let ct = fixed_top;
    let content_h = h.saturating_sub(fixed_top + fixed_bottom);
    // 内容区太小则不做拼接（避免零碎结果）。
    if content_h < 8 {
        return no_match(h);
    }
    // 至少保留约 1/5 内容区作重叠区，允许用户滚得快一点。
    let min_overlap = (content_h / 5).max(8);
    let max_shift = content_h.saturating_sub(min_overlap).max(1);
    // 有信息量行的前缀和：每个候选位移都能 O(1) 拿到分母。
    let pre = info_prefix(ps);

    // best = (得分, 位移, 是否向上)；need = 还在被接受的分数下限（用于提前放弃候选）。
    let mut best: Option<(f32, u32, bool)> = None;
    let mut need = params.min_ratio;
    // `s=0` 取**真实分数**（need=0 关掉剪枝）：只把「有信息量行不够」当作 Page 空白，
    // 不能把「s=0 得分低」也当成空白页 —— 否则大面积背景的页面（论坛帖、白底文档）
    // 会在这条分支里被判成「没滚」，后面的候选位移一个都不会试（issue #196 复现）。
    match score(ps, ns, &pre, ct, content_h, 0, false, 0.0) {
        Some(sc) => best = Some((sc, 0, false)),
        None => {
            // 有信息量行不足（空白页 / 纯色画面）：退回全行比对，只用来判断「是否静止」。
            let eq = (0..content_h)
                .filter(|i| sig_match(&ps[(ct + i) as usize], &ns[(ct + i) as usize]))
                .count() as u32;
            if eq as f32 / content_h as f32 >= params.min_ratio {
                return still(h);
            }
        }
    }
    for up in [false, true] {
        for s in 1..=max_shift {
            let Some(sc) = score(ps, ns, &pre, ct, content_h, s, up, need) else {
                continue;
            };
            if best.is_none_or(|(b, _, _)| sc > b + TIE_EPS) {
                best = Some((sc, s, up));
                need = (sc + TIE_EPS).min(1.0);
            }
        }
    }

    match best {
        Some((sc, _, _)) if sc < params.min_ratio => no_match(h),
        Some((_, 0, _)) => still(h),
        Some((_, s, up)) => {
            if up {
                up_match(ct, s)
            } else {
                down_match(ct, content_h, s)
            }
        }
        None => no_match(h),
    }
}

/// 对位移 `s` 计分：返回「有信息量行中匹配的占比」。
/// 有信息量行太少、或剩余行全匹配也达不到 `need` 时返回 `None`（不可信）。
#[allow(clippy::too_many_arguments)]
fn score(ps: &[RowSig], ns: &[RowSig], pre: &[u32], ct: u32, ch: u32, s: u32, up: bool, need: f32) -> Option<f32> {
    let overlap = ch - s;
    // 向下滚：prev[ct+s+i] vs new[ct+i]；向上滚：prev[ct+i] vs new[ct+s+i]。
    let (a0, b0) = if up { (ct, ct + s) } else { (ct + s, ct) };
    // 分母 = 窗口内有信息量的行数，O(1) 取前缀和（逐候选重扫会让静止帧白烧一遍全屏）。
    let total = pre[(a0 + overlap) as usize] - pre[a0 as usize];
    if total < MIN_INFO_ROWS {
        return None;
    }
    let denom = total as f32;
    let mut matched = 0u32;
    let mut seen = 0u32;
    for i in 0..overlap {
        let a = &ps[(a0 + i) as usize];
        if !a.info {
            continue;
        }
        seen += 1;
        if sig_match(a, &ns[(b0 + i) as usize]) {
            matched += 1;
        } else if ((matched + (total - seen)) as f32) < need * denom {
            // 剩余行全匹配也达不到要求：提前放弃这个候选位移。
            return None;
        }
    }
    Some(matched as f32 / denom)
}

fn no_match(h: u32) -> Match {
    Match {
        offset: 0,
        start: h,
        end: h,
        confident: false,
    }
}

fn still(h: u32) -> Match {
    Match {
        offset: 0,
        start: h,
        end: h,
        confident: true,
    }
}

fn down_match(ct: u32, content_h: u32, s: u32) -> Match {
    Match {
        offset: s as i32,
        start: ct + content_h - s,
        end: ct + content_h,
        confident: true,
    }
}

fn up_match(ct: u32, s: u32) -> Match {
    Match {
        offset: -(s as i32),
        start: ct,
        end: ct + s,
        confident: true,
    }
}
