// SPDX-License-Identifier: GPL-3.0-only
//! UIA 树向下钻取（CAP-6 二级 / ADR 0039 / ADR 0056）：从目标窗口的元素树里挑出
//! 「包含光标的、一路最深」的那条路径，返回由浅到深的矩形列表。
//!
//! **不在这里做任何 COM 初始化**——`IUIAutomation` 等对象由调用方（`worker` 线程）持有，
//! 这里只跑纯遍历逻辑，所以是同步的、可单测的（除 COM 元素本身）。
//!
//! 改这里时要同步改 `examples/dom-probe.rs` 的 `dig`：探针靠复制这段逻辑来复现真实行为，
//! 两边不同步时探针会给出**假绿灯**（issue #269 就是这么漏掉 Edge 问题的）。

use windows::Win32::Foundation::RECT;
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationCacheRequest, IUIAutomationElement, UIA_E_TIMEOUT,
};
use windows::core::HRESULT;

use super::debug;
use super::geom;
use super::geom::Rect4;

/// 向下最多钻几层（实测 Chromium 到按钮级要 14–16 层，见 `docs/uia-probe.md` 第七轮）。
const MAX_DEPTH: usize = 16;
/// 一次下钻最多发起几次跨进程取子元素调用（`BuildUpdatedCache`）。
/// 按层批量预取后一层只需 1 次调用，**不再按元素个数计**——旧的 400 节点上限
/// 会在兄弟很多的容器上提前截断：光标所在元素还没扫到就停在外层容器（issue #286）。
const NODE_BUDGET: usize = 400;
/// 面积并列时最多试几个兄弟分支（只为避开同尺寸的合成层，见 `child_at`）。
const TIE_TRIES: usize = 4;

/// 下钻失败（通常是超时）：带上可读描述与「是否超时」。
/// 只有超时会在覆盖层侧触发熔断，其它错误仍按原来的空结果处理。
pub(super) struct DrillError {
    pub(super) message: String,
    pub(super) timed_out: bool,
}

impl std::fmt::Debug for DrillError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// 判断 HRESULT 是否是超时：
/// - `UIA_E_TIMEOUT`（0x80131505，.NET 风格的 TimeoutException）
/// - `HRESULT_FROM_WIN32(ERROR_TIMEOUT)`（0x800705B4，实测无响应窗口返回的是这个，
///   `docs/uia-probe.md` 第四轮日志里那条「由于超时时间已过」就是它）
fn is_timeout(code: HRESULT) -> bool {
    let raw = code.0 as u32;
    raw == UIA_E_TIMEOUT || raw == 0x8007_05B4
}

fn from_error(e: windows::core::Error) -> DrillError {
    DrillError {
        timed_out: is_timeout(e.code()),
        message: format!("{}（0x{:08X}）", e.message(), e.code().0 as u32),
    }
}

/// 从**目标窗口自己的元素树**往下找「包含光标的那个子元素」，返回「由深到浅」的层级矩形。
///
/// 每次展开一个节点用 `BuildUpdatedCache(Element|Children)` **一次取回整层子元素**
/// （issue #286），不再靠 `ControlViewWalker` 逐兄弟跳进程。
/// 按层批量预取需调用方传入 `kids_cache`（见 `worker::build_kids_cache`）。
///
/// 为什么不用 `ElementFromPoint`：它做的是**全局命中测试**，而截图覆盖层铺满屏幕且最上层，
/// 于是一定先命中覆盖层自己（实测日志：`根进程 …(airsnip.overlay)`）——控件级永远不会生效。
/// 从 `ElementFromHandle` 向下走则完全不依赖全局命中：覆盖层、全屏遮挡物都影响不到它。
pub(super) fn levels_at(
    uia: &IUIAutomation,
    cache: &IUIAutomationCacheRequest,
    kids_cache: &IUIAutomationCacheRequest,
    hwnd: isize,
    point: (i32, i32),
    frame: Rect4,
) -> Result<Vec<Rect4>, DrillError> {
    let h = windows::Win32::Foundation::HWND(hwnd as *mut core::ffi::c_void);
    let root = match unsafe { uia.ElementFromHandleBuildCache(h, cache) } {
        Ok(e) => e,
        Err(e) => return Err(from_error(e)),
    };
    // 由浅到深走一遍，只进「包含光标、面积最小」的那个子元素
    let mut path: Vec<Rect4> = Vec::new();
    let mut cur = root;
    let mut budget = NODE_BUDGET;
    let mut preloaded: Option<Vec<IUIAutomationElement>> = None;
    for _ in 0..MAX_DEPTH {
        let Some((child, rect, kids)) = child_at(kids_cache, &cur, point, &mut budget, preloaded.take())? else {
            break;
        };
        // 裁到窗口边框：Chromium 常给出比窗口还大的元素（整页滚动区）
        let Some(c) = geom::clip(rect, frame) else {
            break;
        };
        // 与窗口**等大**的层选了也等于整窗，本身没有信息量，**不记进层级**。
        // 但绝不能就此停止下钻：Edge 最大化时 `NonClientView` / `BrowserView` 与 DWM 边框
        // 完全等大（2512×1440），一路等大到底才能真正到 `Document`（issue #269 实测反馈）。
        // 旧实现在这里 `break`，于是 Chrome（普通窗口、DWM 比内容大）能用、Edge 不行。
        if c.2 < frame.2 || c.3 < frame.3 {
            path.push(c);
        }
        cur = child;
        preloaded = kids;
    }
    // 一点子元素都没拿到（自绘界面 / UWP 宿主）：至少给一层「客户区」。
    // 截窗口内容而不要标题栏与边框是高频需求，而这层不靠 UIA，两个 Win32 调用就能拿。
    if path.is_empty()
        && let Some(ca) = geom::client_area(hwnd, frame)
    {
        path.push(ca);
    }
    debug(&format!(
        "点({},{}) 框 {:?} → 下钻 {} 层 {:?}",
        point.0,
        point.1,
        frame,
        path.len(),
        path
    ));
    // 由深到浅给覆盖层用（滚轮往上是父级）
    path.reverse();
    Ok(path)
}

/// 在 `parent` 的子元素里挑包含光标的那个，返回元素与其矩形。
///
/// 首选**面积最小**的，但面积并列时优先「还能继续下钻」的分支——浏览器里
/// `BrowserRootView` 与 `Intermediate D3D Window` 是两个同面积兄弟节点，后者是合成层、
/// 没有子元素，按「取第一个最小值」会永远停在整块内容区（issue #269 的根因之一）。
/// `budget` 是这次查询的跨进程调用预算（每次 `BuildUpdatedCache` 扣 1）；
/// 单层子元素已经一次取回，逐元素读缓存属性是本地开销，**不再按元素个数截断**。
/// 返回选中元素、它的矩形、以及已经取过的它的子元素列表（留给下一层，避免重复跳进程）。
fn child_at(
    kids_cache: &IUIAutomationCacheRequest,
    parent: &IUIAutomationElement,
    point: (i32, i32),
    budget: &mut usize,
    preloaded: Option<Vec<IUIAutomationElement>>,
) -> Result<Option<(IUIAutomationElement, Rect4, Option<Vec<IUIAutomationElement>>)>, DrillError> {
    let children = match preloaded {
        Some(c) => c,
        None => match cached_children(parent, kids_cache, budget) {
            Ok(c) => c,
            Err(e) => return Err(from_error(e)),
        },
    };
    // 含光标的候选先收集起来：面积最小的那个不一定能继续下钻（见函数文档），
    // 得回头在「等面积的几个」里挑一个能钻得动的。
    // `all` / `rects` 与候选同下标，后者为 `None` 的元素不可能进 `cands`。
    let mut all: Vec<IUIAutomationElement> = Vec::new();
    let mut rects: Vec<Option<Rect4>> = Vec::new();
    let mut cands: Vec<usize> = Vec::new();
    for child in children {
        let i = all.len();
        let r = rect_of(&child);
        all.push(child.clone());
        rects.push(r);
        // 离屏 / 已隐藏节点（滚出视口、折叠面板）仍可能带旧矩形，若参与最小面积选择
        // 会把真正可见的控件压掉（issue #285）。`IsOffscreen` 缺失时当作可见，不误杀。
        if keep_candidate(r, is_offscreen(&child), point) {
            cands.push(i);
        }
    }
    // 并列分支探测：超时错误必须上抛（不当作「没子元素」），否则会选错分支且丢熔断标记。
    let mut probed: Vec<(usize, Vec<IUIAutomationElement>)> = Vec::new();
    let picked = pick_candidate(&cands, &rects, |i| {
        let kids = match cached_children(&all[i], kids_cache, budget) {
            Ok(k) => k,
            Err(e) => return Err(from_error(e)),
        };
        let has = !kids.is_empty();
        probed.push((i, kids));
        Ok(has)
    })?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let Some(rect) = rects[picked] else {
        return Ok(None);
    };
    let kids = probed.into_iter().find(|(i, _)| *i == picked).map(|(_, k)| k);
    Ok(Some((all[picked].clone(), rect, kids)))
}

/// 一次跨进程调用取回 `parent` 的全部直接子元素（`TreeScope_Element | TreeScope_Children`
/// + `ControlViewCondition`，与 `ControlViewWalker` 同一套筛选）。
/// 没有子元素时 `GetCachedChildren` 返回空指针（windows-rs 层表现为 `code == 0` 的 Err），
/// 当作空列表，不当成失败。
fn cached_children(
    parent: &IUIAutomationElement,
    kids_cache: &IUIAutomationCacheRequest,
    budget: &mut usize,
) -> Result<Vec<IUIAutomationElement>, windows::core::Error> {
    if *budget == 0 {
        return Ok(Vec::new());
    }
    *budget -= 1;
    let updated = unsafe { parent.BuildUpdatedCache(kids_cache) }?;
    let arr = match unsafe { updated.GetCachedChildren() } {
        Ok(a) => a,
        Err(e) if e.code() == HRESULT(0) => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let n = unsafe { arr.Length() }.unwrap_or(0).max(0) as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        if let Ok(el) = unsafe { arr.GetElement(i as i32) } {
            out.push(el);
        }
    }
    Ok(out)
}

/// 候选筛选的纯函数部分（issue #285）：包含光标且不报告离屏。`rect` 为 `None` 或
/// `offscreen` 为真都排除；单测直接跑这里，不依赖 COM。
fn keep_candidate(rect: Option<Rect4>, offscreen: bool, point: (i32, i32)) -> bool {
    !offscreen && rect.is_some_and(|r| geom::contains(r, point))
}

/// 从候选下标里挑一个（纯函数，issue #285）：**只在面积最小的一组里**挑能继续下钻的，
/// 都不行就取第一个（面积最小那个本身仍是一档有效层级）；`first` 也必须参与下钻检查，
/// 否则两个等大兄弟都能下钻时会漏掉它。不跨组回退——那只把「更细」换成「更粗」。
/// `can_drill` 返回 `Result`：探测超时等错误上抛，不当作「没子元素」。
fn pick_candidate(
    cands: &[usize],
    rects: &[Option<Rect4>],
    mut can_drill: impl FnMut(usize) -> Result<bool, DrillError>,
) -> Result<Option<usize>, DrillError> {
    let Some(smallest) = cands.iter().filter_map(|&i| rects[i].map(area)).min() else {
        return Ok(None);
    };
    let tied: Vec<usize> = cands
        .iter()
        .copied()
        .filter(|&i| rects[i].is_some_and(|r| area(r) == smallest))
        .collect();
    for &i in tied.iter().take(TIE_TRIES) {
        if can_drill(i)? {
            return Ok(Some(i));
        }
    }
    Ok(tied.first().copied())
}

fn area((_, _, w, h): Rect4) -> i64 {
    w as i64 * h as i64
}

fn rect_of(el: &IUIAutomationElement) -> Option<Rect4> {
    unsafe {
        let rc: RECT = el.CachedBoundingRectangle().ok()?;
        Some((rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top))
    }
}

/// 缓存属性里查 `IsOffscreen`：查询失败（provider 不支持 / 未缓存）当作可见。
fn is_offscreen(el: &IUIAutomationElement) -> bool {
    unsafe { el.CachedIsOffscreen().map(|v| v.as_bool()).unwrap_or(false) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 两种超时错误码都认（实测窗口返回 0x800705B4，不是 UIA_E_TIMEOUT）。
    #[test]
    fn timeout_codes_both_recognized() {
        assert!(is_timeout(HRESULT(UIA_E_TIMEOUT as i32)));
        assert!(is_timeout(HRESULT(0x8007_05B4u32 as i32)));
        assert!(!is_timeout(HRESULT(0x8007_0005u32 as i32))); // E_ACCESSDENIED
    }

    /// 离屏节点不参与候选（issue #285）：即使它的矩形压着光标，也不能把可见控件压掉。
    #[test]
    fn offscreen_node_is_not_a_candidate() {
        let hit = Some((10, 10, 50, 20));
        assert!(keep_candidate(hit, false, (20, 20)), "可见且含光标应保留");
        assert!(!keep_candidate(hit, true, (20, 20)), "离屏必须排除");
        assert!(!keep_candidate(hit, false, (500, 500)), "不含光标排除");
        assert!(!keep_candidate(None, false, (20, 20)), "没矩形排除");
    }

    /// 并列分支挑选（issue #285）：`first` 也要试能否下钻，两个等大兄弟都能钻时不能漏掉它。
    #[test]
    fn first_tied_branch_is_also_probed_for_children() {
        let ok = |f: fn(usize) -> bool| move |i: usize| Ok(f(i));
        let ok_all = |_| Ok(true);
        let rects = vec![Some((0, 0, 40, 20)), Some((0, 0, 40, 20)), Some((0, 0, 80, 80))];
        // 两个等大兄弟（0、1）都能下钻 → 选第一个，不跳过它选第二个
        assert_eq!(pick_candidate(&[0, 1, 2], &rects, ok_all).unwrap(), Some(0));
        // 只有第二个能下钻 → 选第二个
        assert_eq!(pick_candidate(&[0, 1, 2], &rects, ok(|i| i == 1)).unwrap(), Some(1));
        // 都不能下钻 → 取面积最小的第一个（不回退到更大的 2）
        assert_eq!(pick_candidate(&[0, 1, 2], &rects, ok(|_| false)).unwrap(), Some(0));
        // 但面积更小的另一个组优先（不跨组）
        let rects2 = vec![Some((0, 0, 80, 80)), Some((0, 0, 40, 20))];
        assert_eq!(pick_candidate(&[0, 1], &rects2, ok_all).unwrap(), Some(1));
        // 探测超时上抛，不静默回退到 tied.first()
        let err = pick_candidate(&[0, 1], &rects, |_| {
            Err(DrillError {
                message: "timeout".into(),
                timed_out: true,
            })
        });
        assert!(err.is_err(), "探测超时必须上抛");
    }
}
