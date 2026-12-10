// SPDX-License-Identifier: GPL-3.0-only
//! 窗口吸附（CAP-6，issue #62，ADR 0037）：没有选区时悬停高亮光标下的顶层窗口矩形，单击即选中；
//! 按下后拖出 `CLICK_SLOP` 退回自由框选。候选只在没有选区时存在，与选中态互斥。
//! 命中查询见 `hit`（Z 序枚举 + DWM 扩展边框），候选框绘制见 `draw`，
//! 候选框过渡动画见 `anim`，控件级下钻（UIA）的调度见 `control`，
//! 候选推进与脏区见 `update`。

mod anim;
mod control;
mod draw;
mod hit;
mod levels;
mod update;

pub(in crate::overlay) use draw::{draw_candidate, shade_candidate};
pub(in crate::overlay) use update::candidate_text_rect;

use super::geometry::SelRect;
use super::surface::DIM_K;

/// 窗口候选的亮度（ADR 0037）：在原图基础上只压暗四分之一（暗化量取 `DIM_K` 的四分之一）。
/// 不回贴原图而是「半亮」，因为候选常常就是整屏（任务栏自动隐藏 + 窗口最大化、全屏窗口）——
/// 全亮的话暗化一点不剩，用户看不出覆盖层已经生效，只会以为 F1 没反应。
/// 但也不宜太暗（初版是暗化量减半 = 195 / 76%，实测窗口偏灰），取四分之一 = 225 / 88%。
///
/// 控件级下钻（ADR 0039）后这里只负责**窗口**这一档：控件矩形直接回贴原图（全亮），
/// 于是亮度分三档「桌面暗 < 窗口半亮 < 控件全亮」——窗口内部不再出现「一半亮一半暗」的断层。
pub(super) const CAND_K: u32 = DIM_K + (256 - DIM_K) * 3 / 4;

/// 亮度不变量（编译期就能判定，写错直接编译失败）：候选必须落在「暗图 < 候选 < 原图」之间。
/// 候选占满屏时，这个差值就是「F1 到底生效了没」的唯一信号。
const _: () = assert!(
    CAND_K > DIM_K && CAND_K < 256,
    "候选亮度必须在暗图与原图之间（ADR 0037）"
);

/// 窗口档的取值口径（ADR 0037 / ADR 0039 §14）：约 88%（225）。
/// 太低（初版的 195 / 76%）实测窗口偏灰；太高就与控件全亮（255）挤在一起，两层分不出来。
const _: () = assert!(
    CAND_K >= 215 && CAND_K <= 240,
    "窗口档应取约 88%（225），别偏回 76% 也别贴近全亮"
);

/// 按下时的「候选待定」：按下点 + 候选矩形（拖出阈值就作废，见 `interaction::mouse`）。
#[derive(Clone, Copy)]
pub(super) struct Pending {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) rect: SelRect,
}

/// 候选的矩形还在，不重查的光标移动上限（像素）：在「大元素」（比如整个文档）里
/// 光标小范围移动时不必重查，超过它才重新下钻。
pub(super) const REQUERY_STEP: i32 = 24;
/// 上一次查询什么都没拿到（该程序不暴露子元素，比如自绘界面 / UWP 宿主）时，
/// 要用大得多的步长才重试，否则鼠标每挪一点就白查一次。
pub(super) const REQUERY_STEP_EMPTY: i32 = 120;

/// 候选框过渡定时器 id（实现在 `anim`，这里转发一份供 `wndproc` 与 `recapture` 用）。
pub(super) const ANIM_TIMER_ID: usize = anim::TIMER_ID;

/// 吸附状态（CAP-6 / ADR 0037 / ADR 0039）。
#[derive(Default)]
pub(super) struct Snap {
    /// 当前要高亮的矩形（覆盖层坐标）：整窗或已识别出的控件。
    pub(super) candidate: Option<SelRect>,
    /// 候选对应的窗口句柄（原生值，0 = 无候选）。
    pub(super) hwnd: isize,
    /// 当前窗口的整窗矩形（候选的兜底层级，控件级回包未到时就是它）。
    pub(super) window: Option<SelRect>,
    /// 上一帧画过的窗口矩形：换窗口 / 窗口移动时它要从半亮改回暗，整块得重绘。
    prev_window: Option<SelRect>,
    /// 控件层级（由深到浅，已裁到窗口内）；空 = 没有更细的信息。
    pub(super) levels: levels::Levels,
    /// 上次发起控件级查询时的光标位置（覆盖层坐标）。
    pub(super) last_query: Option<(i32, i32)>,
    /// 正在做的大小过渡（`None` = 静止）。
    pub(super) anim: Option<anim::Anim>,
    /// 按下但还没决定「选整窗」还是「自由框选」。
    pub(super) pending: Option<Pending>,
}

impl Snap {
    /// 当前候选窗口句柄。
    pub(super) fn hwnd(&self) -> isize {
        self.hwnd
    }

    /// 当前窗口的整窗矩形。
    pub(super) fn window(&self) -> Option<SelRect> {
        self.window
    }

    /// 换上新的候选窗口（hwnd 或整窗矩形变了才调用）：先给整窗，控件级回包到了再细化。
    /// 旧窗口记在 `prev_window` 里——它的半亮区域要整块改回暗（见 `snap_to`）。
    pub(super) fn set_window(&mut self, hwnd: isize, rect: SelRect) {
        self.hwnd = hwnd;
        self.prev_window = self.window;
        self.window = Some(rect);
        self.levels.clear();
        self.last_query = None;
        self.candidate = Some(rect);
    }

    /// 取走「上一帧的窗口」：只有换过窗口（或窗口移动过）时才 `Some`。
    pub(super) fn take_prev_window(&mut self) -> Option<SelRect> {
        self.prev_window.take()
    }

    /// 当前候选是否已下钻到控件层（比整窗更细）：决定渲染时要不要回贴原图成全亮。
    /// 整窗一档（含滚轮爬回整窗）必须保持半亮——最大化窗口 / 全屏窗口占满屏时要靠它
    /// 看出覆盖层已经生效（ADR 0037），所以不能简单地「总是回贴原图」。
    pub(super) fn is_finer_than_window(&self) -> bool {
        matches!((self.candidate, self.window), (Some(c), Some(w)) if c != w)
    }

    /// 这次鼠标位置是否需要重新查控件级（ADR 0039）：
    /// - 光标还在当前候选内部、且没走远 → 不必重查（避免每次鼠标移动发一次请求）；
    /// - 光标离开候选（跨到另一个控件）→ 立即重查；
    /// - 光标在候选内但已走 `REQUERY_STEP` 以上 → 也重查（否则在大元素里永远细化不下去）。
    pub(super) fn needs_query(&self, x: i32, y: i32) -> bool {
        let step = if self.levels.is_empty() {
            REQUERY_STEP_EMPTY
        } else {
            REQUERY_STEP
        };
        // 过渡中拿**终点**判「还在不在里面」：插值矩形还没长到终点时，光标其实已经在目标控件上，
        // 用中间帧会误判成「离开候选」而每帧重发一次查询。
        let shown = self.anim.map_or(self.candidate, |a| Some(a.target()));
        let inside = shown.is_some_and(|c| c.contains(x, y));
        let far = self
            .last_query
            .is_none_or(|(lx, ly)| (x - lx).abs() >= step || (y - ly).abs() >= step);
        !inside || far
    }

    /// 记下这次查询的光标位置。
    pub(super) fn mark_queried(&mut self, x: i32, y: i32) {
        self.last_query = Some((x, y));
    }

    /// 直接换显示矩形（不做动画）。
    pub(super) fn set_candidate(&mut self, rect: SelRect) {
        self.candidate = Some(rect);
        self.anim = None;
    }

    /// 开始向 `target` 过渡：`candidate` 暂时保持不动，由定时器逐帧推。
    /// 动画中途又来了新目标时，从**当前显示位置**重新开始，看起来是连续的。
    pub(super) fn start_anim(&mut self, target: SelRect) {
        let from = self.candidate.unwrap_or(target);
        self.anim = Some(anim::Anim::new(from, target));
    }

    /// 推一帧：返回 `(上一帧显示, 这一帧显示, 是否结束)`；没在过渡时返回 `None`。
    pub(super) fn anim_tick(&mut self) -> Option<(SelRect, SelRect, bool)> {
        let anim = self.anim.as_mut()?;
        let (prev, next, done) = anim.advance();
        self.candidate = Some(next);
        if done {
            self.anim = None;
        }
        Some((prev, next, done))
    }

    /// 立即结束过渡（按下取候选前必须调，否则会选中一个中间矩形）。
    pub(super) fn finish_anim(&mut self) {
        if let Some(anim) = self.anim.take() {
            self.candidate = Some(anim.target());
        }
    }

    /// 回包到了：记下层级，返回应该显示的目标（最深一级）；没变化返回 `None`。
    pub(super) fn set_levels(&mut self, levels: Vec<SelRect>) -> Option<SelRect> {
        let target = self.levels.set(levels)?;
        (self.candidate != Some(target)).then_some(target)
    }

    /// 滚轮爬层级：`up` = 往父级（更粗）、否则往更深。返回新目标（已是最后一层时返回 `None`）。
    pub(super) fn climb(&mut self, up: bool) -> Option<SelRect> {
        self.levels.climb(up, self.window)
    }

    /// 清空候选，返回（旧候选, 旧窗口）：窗口那部份的半亮区要整块改回暗。
    pub(super) fn clear(&mut self) -> (Option<SelRect>, Option<SelRect>) {
        self.hwnd = 0;
        self.prev_window = None;
        self.levels.clear();
        self.last_query = None;
        self.anim = None;
        (self.candidate.take(), self.window.take())
    }
}

#[cfg(test)]
mod tests;
