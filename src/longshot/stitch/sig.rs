// SPDX-License-Identifier: GPL-3.0-only
//! 行签名（LNG-4）：把一帧的每一行切成 8 段各算哈希，供条带匹配与固定区域检测使用。
//!
//! 整行一个哈希要求像素完全一致，视口里只要有轮播图 / GIF / 闪烁光标 / 进度条，
//! 这些行就整行不匹配；阈值又硬，动画占内容区一成以上就必然定位失败（issue #157 / #196）。
//! 现在每行切成 8 段各算哈希，**8 段里有 5 段一致就算这行相同**。
//!
//! 帧签名可缓存（`Signs`）：调用方只需每拍算新帧，上一帧的签名直接复用。

/// 每行切成的分段数。动画只占行的一部分宽度时，其余分段仍可匹配。
const SEGS: usize = 8;
/// 一行里至少多少段一致才算「这行相同」。
const SEG_MIN_EQ: usize = 5;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// 行签名：分段哈希 + 是否「有信息量」。
#[derive(Clone, Copy)]
pub(super) struct RowSig {
    pub(super) seg: [u64; SEGS],
    /// 与上一行签名不同才算有信息量（空白 / 纯色 / 重复行不计分，避免灌水）。
    pub(super) info: bool,
}

fn seg_hash(bytes: &[u8]) -> u64 {
    let mut h = FNV_OFFSET;
    // 每 2 个像素抽 1 个：240px 的分段仍有 120 个采样点，足够区分行，成本减半。
    for c in bytes.chunks(8).step_by(2) {
        let v = match *c {
            [c0, c1, c2, c3, c4, c5, c6, c7] => u64::from_le_bytes([c0, c1, c2, c3, c4, c5, c6, c7]),
            ref tail => tail
                .iter()
                .enumerate()
                .fold(0u64, |v, (i, &b)| v | (b as u64) << (8 * i)),
        };
        h = (h ^ v).wrapping_mul(FNV_PRIME);
    }
    h
}

/// 计算每行签名（长度 = 行数）。
fn row_sigs(frame: &[u8], w: u32, h: u32) -> Vec<RowSig> {
    let px = w as usize;
    let stride = px * 4;
    let mut out: Vec<RowSig> = Vec::with_capacity(h as usize);
    for y in 0..h as usize {
        let row = &frame[y * stride..(y + 1) * stride];
        let mut seg = [0u64; SEGS];
        for (k, s) in seg.iter_mut().enumerate() {
            let a = k * px / SEGS * 4;
            let b = (k + 1) * px / SEGS * 4;
            *s = seg_hash(&row[a..b]);
        }
        let info = out.last().is_none_or(|p: &RowSig| p.seg != seg);
        out.push(RowSig { seg, info });
    }
    out
}

/// 两行是否「基本一致」：足够多的分段相同即可（容忍局部动画）。
#[inline]
pub(super) fn sig_match(a: &RowSig, b: &RowSig) -> bool {
    let mut eq = 0;
    for k in 0..SEGS {
        if a.seg[k] == b.seg[k] {
            eq += 1;
        }
    }
    eq >= SEG_MIN_EQ
}

/// 一帧的行签名。调用方可缓存上一帧的签名，每拍只算新帧。
#[derive(Default)]
pub struct Signs {
    pub(super) sigs: Vec<RowSig>,
}

impl Signs {
    pub fn new(frame: &[u8], w: u32, h: u32) -> Self {
        Self {
            sigs: row_sigs(frame, w, h),
        }
    }

    /// 诊断：与另一帧「同位置行不一致」的占比。
    /// 1.0 = 逐行都变了，0.0 = 画面完全没变（用它区分「真没动」与「抓到了旧帧」）。
    pub fn changed_ratio(&self, other: &Signs, h: u32) -> f32 {
        let h = h as usize;
        if self.sigs.len() < h || other.sigs.len() < h || h == 0 {
            return 0.0;
        }
        let diff = (0..h).filter(|&i| !sig_match(&self.sigs[i], &other.sigs[i])).count();
        diff as f32 / h as f32
    }

    /// 诊断：有信息量行数（分数分母，太小说明页面几乎没内容）。
    pub fn info_rows(&self, h: u32) -> u32 {
        let h = (h as usize).min(self.sigs.len());
        self.sigs[..h].iter().filter(|s| s.info).count() as u32
    }
}

/// 有信息量行的前缀和（长度 = 行数 + 1）。
pub(super) fn info_prefix(sigs: &[RowSig]) -> Vec<u32> {
    let mut pre = Vec::with_capacity(sigs.len() + 1);
    pre.push(0);
    for s in sigs {
        let last = pre[pre.len() - 1];
        pre.push(last + u32::from(s.info));
    }
    pre
}
