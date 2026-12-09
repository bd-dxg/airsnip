// SPDX-License-Identifier: GPL-3.0-only
//! 长截图拼接引擎（LNG-1/4/5/6/10）：数据面，维护拼接画布、固定页眉/页脚、
//! 高度上限与撤销段历史。纯逻辑，不依赖窗口（滚动由 `scroll` 模块负责）。
//!
//! 帧流时序：`seed(首帧)` 仅缓冲；此后每帧 `push(frame, h)` 内部用上一帧做
//! 固定区域检测与条带定位。首帧直接入画布，页眉/页脚留到**第一次真实滚动**时
//! 再检测（第二帧通常还没滚，两帧完全相同、检测不出东西，会把页眉高判成 0）。
//!
//! `prev` 始终是「最后一次成功拼入画布的帧」：定位失败 / 无位移都不更新它，
//! 否则中间那段内容会永久丢掉（issue #157 / #196）。
//!
//! 分工：本文件状态结构与构造，`push` 帧推进（含页眉页脚检测、粘滞列调度），
//! `out` 导出（缩略图 / 整图 / 撤销段）。

mod out;
mod push;

#[cfg(test)]
mod tests;

use super::rows::RowBuffer;
use super::stitch::{Params, Signs};

/// 连续多少拍「画面在变却定位失败」就认定抓帧有问题（≈0.25s，与状态条一拍 60ms 对齐）。
const FAIL_CHANGED_HINT: u32 = 4;
/// 「画面在变」的门槛：同位置行不一致的占比。
const FAIL_CHANGED_MIN: f32 = 0.3;

/// 拼接画布：宽度固定为视口宽，高度随帧增长。
pub struct Canvas {
    /// 视口宽（像素）。
    pub(super) w: u32,
    /// 内容区画布（不含固定页眉/页脚）。
    pub(super) rows: RowBuffer,
    /// 首帧缓冲（首次 `push` 时入画布，页眉/页脚稍后检测）。
    pub(super) first: Option<Vec<u8>>,
    /// 上一帧（固定区域检测与定位用）：始终是最后一次成功拼入的帧。
    pub(super) prev: Vec<u8>,
    /// 上一帧的行签名（每拍只算新帧，省一半签名成本）。
    pub(super) prev_sigs: Signs,
    /// 页眉/页脚是否已确认（首次出现真实滚动时检测一次）。
    pub(super) fixed_done: bool,
    /// 要遮掉的静态列区间与填充色（粘滞侧栏 / 滚动条）：只在结果顶部保留一次。
    pub(super) masks: Vec<(u32, u32, [u8; 4])>,
    /// 静态列检测已试过几次（最多攒够 3 次，避免白底页面每拍都扫全屏）。
    pub(super) mask_tries: u8,
    /// 已确认的固定页眉（首帧顶部行，最终置于画布顶部）。
    pub(super) header: Vec<u8>,
    pub(super) header_h: u32,
    /// 已确认的固定页脚（首帧底部行，最终置于画布底部）。
    pub(super) footer: Vec<u8>,
    pub(super) footer_h: u32,
    pub(super) params: Params,
    pub(super) max_height: u32,
    /// 连续无位移帧数（LNG-6：达到上限即到底）。
    pub still_run: u32,
    /// 连续「画面在变却定位失败」的拍数：典型是半透明窗口（背景不透明度 < 100%）
    /// 抓不到可比帧，状态条据此换成更具体的提示（见 `suspect_transparency`）。
    pub(super) fail_changed_run: u32,
    /// 已拼内容行数（不含页眉/页脚）。
    pub content_rows: u32,
    /// 段历史（撤销最后一段用）：(是否在顶部插入, 行数)。
    pub(super) segments: Vec<(bool, u32)>,
    /// 已处理的帧数（只用于调试抽样落盘）。
    pub(super) pushes: u32,
}

/// 单步结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// 成功拼入一段。`offset` 本帧相对上一帧滚动像素（>0 向下），`rows` 新增行数。
    Appended { offset: i32, rows: u32 },
    /// 无位移（到页底或用户未滚）。
    Still,
    /// 定位失败（画面变化太快 / 内容不连续）。
    Failed,
    /// 已达高度上限。
    Limit,
}

impl Canvas {
    pub fn new(w: u32, params: Params, max_height: u32) -> Self {
        Self {
            w,
            rows: RowBuffer::new(w),
            first: None,
            prev: Vec::new(),
            prev_sigs: Signs::default(),
            fixed_done: false,
            masks: Vec::new(),
            mask_tries: 0,
            header: Vec::new(),
            header_h: 0,
            footer: Vec::new(),
            footer_h: 0,
            params,
            max_height,
            still_run: 0,
            fail_changed_run: 0,
            content_rows: 0,
            segments: Vec::new(),
            pushes: 0,
        }
    }

    pub fn height(&self) -> u32 {
        self.header_h + self.content_rows + self.footer_h
    }

    /// 是否像「半透明窗口」导致抓不到可用帧：连续多拍画面在变却定位不上。
    ///
    /// 只用来换状态条的一句提示，不影响拼接行为（失败仍由调用方按 `Step::Failed` 处理）。
    /// 实测：`BitBlt` 读不到半透明窗口的内容，DDA 能读到但帧与帧时像素不可比（alpha 混合）。
    /// 机理与数据见 `docs/longshot-known-issues.md`。
    pub fn suspect_transparency(&self) -> bool {
        self.fail_changed_run >= FAIL_CHANGED_HINT
    }

    /// 缓冲首帧。画布实际在第二次推帧时建立。
    pub fn seed(&mut self, frame: &[u8]) {
        self.first = Some(frame.to_vec());
    }

    /// 处理一帧。`frame` 与上一帧同尺寸（宽 `w`、高 `h`）。
    pub fn push(&mut self, frame: &[u8], h: u32) -> Step {
        // 首帧推入：整帧先入画布。页眉/页脚留到第一次真实滚动时再检测
        //（此刻用户通常还没滚动，两帧完全相同，检测不出来）。
        if let Some(first) = self.first.take() {
            self.rows.append(&first, 0, h);
            self.content_rows = self.rows.height();
            self.prev_sigs = Signs::new(&first, self.w, h);
            self.prev = first;
        }
        self.push_inner(frame, h)
    }
}
