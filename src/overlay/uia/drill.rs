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
    IUIAutomation, IUIAutomationCacheRequest, IUIAutomationElement, IUIAutomationTreeWalker,
};

use super::debug;
use super::geom;
use super::geom::Rect4;

/// 向下最多钻几层（实测 Chromium 到按钮级要 14–16 层，见 `docs/uia-probe.md` 第七轮）。
const MAX_DEPTH: usize = 16;
/// 一次查询最多访问多少个元素（树可能很大，比如 Chromium 上千节点，必须能随时停）。
const NODE_BUDGET: usize = 400;
/// 面积并列时最多试几个兄弟分支（只为避开同尺寸的合成层，见 `child_at`）。
const TIE_TRIES: usize = 4;

/// 从**目标窗口自己的元素树**往下找「包含光标的那个子元素」，返回「由深到浅」的层级矩形。
///
/// 为什么不用 `ElementFromPoint`：它做的是**全局命中测试**，而截图覆盖层铺满屏幕且最上层，
/// 于是一定先命中覆盖层自己（实测日志：`根进程 …(airsnip.overlay)`）——控件级永远不会生效。
/// 从 `ElementFromHandle` 向下走则完全不依赖全局命中：覆盖层、全屏遮挡物都影响不到它。
pub(super) fn levels_at(
    uia: &IUIAutomation,
    cache: &IUIAutomationCacheRequest,
    walker: &IUIAutomationTreeWalker,
    hwnd: isize,
    point: (i32, i32),
    frame: Rect4,
) -> Vec<Rect4> {
    let h = windows::Win32::Foundation::HWND(hwnd as *mut core::ffi::c_void);
    let root = match unsafe { uia.ElementFromHandleBuildCache(h, cache) } {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };
    // 由浅到深走一遍，只进「包含光标、面积最小」的那个子元素
    let mut path: Vec<Rect4> = Vec::new();
    let mut cur = root;
    let mut budget = NODE_BUDGET;
    for _ in 0..MAX_DEPTH {
        let Some((child, rect)) = child_at(walker, cache, &cur, point, &mut budget) else {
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
    path
}

/// 在 `parent` 的子元素里挑包含光标的那个，返回元素与其矩形。
///
/// 首选**面积最小**的，但面积并列时优先「还能继续下钻」的分支——浏览器里
/// `BrowserRootView` 与 `Intermediate D3D Window` 是两个同面积兄弟节点，后者是合成层、
/// 没有子元素，按「取第一个最小值」会永远停在整块内容区（issue #269 的根因之一）。
/// `budget` 是这次查询的总节点预算：树可能很浅也可能很大（Chromium 上千节点），要能随时停。
fn child_at(
    walker: &IUIAutomationTreeWalker,
    cache: &IUIAutomationCacheRequest,
    parent: &IUIAutomationElement,
    point: (i32, i32),
    budget: &mut usize,
) -> Option<(IUIAutomationElement, Rect4)> {
    let mut child = unsafe { walker.GetFirstChildElementBuildCache(parent, cache) }.ok()?;
    // 含光标的候选先收集起来：面积最小的那个不一定能继续下钻（见函数文档），
    // 得回头在「等面积的几个」里挑一个能钻得动的
    let mut cands: Vec<(IUIAutomationElement, Rect4)> = Vec::new();
    loop {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        if let Some(r) = rect_of(&child)
            && geom::contains(r, point)
        {
            cands.push((child.clone(), r));
        }
        match unsafe { walker.GetNextSiblingElementBuildCache(&child, cache) } {
            Ok(next) => child = next,
            // 走到最后一个兄弟（`Err(S_OK)`）或出错：结束
            Err(_) => break,
        }
    }
    let smallest = cands.iter().map(|(_, r)| area(*r)).min()?;
    // 同面积的合成层最多一两个，所以试前 `TIE_TRIES` 个就够；都不行就取第一个
    // （面积最小的那一个本身仍是一档有效的层级）
    let mut tied = cands.into_iter().filter(|(_, r)| area(*r) == smallest);
    let first = tied.next()?;
    for (el, r) in tied.take(TIE_TRIES) {
        if unsafe { walker.GetFirstChildElementBuildCache(&el, cache) }.is_ok() {
            return Some((el, r));
        }
    }
    Some(first)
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
