// SPDX-License-Identifier: GPL-3.0-only
//! 浏览器网页元素下钻探针（issue #269）。
//!
//! 目的：「控件级捕捉」（ADR 0039）在浏览器里长期只能吸到整块内容区。这个探针把
//! `overlay::uia::worker::query` 的**同一套下钻路径**单独跑一遍，用来判断是
//! 「浏览器不给 DOM」还是「我们下钻的路走错了」，以及要走多少层才到按钮级。
//!
//! 用法（先 `chcp 65001`，否则中文元素名会乱码）：
//! ```text
//! cargo run --release --example dom-probe -- [类名子串] [标题子串] [x y] [--dump]
//! ```
//!
//! - 默认对光标点 + 窗口内三个固定采样点各跑一次，打印每一层的控件类型 / 矩形 / class / name；
//! - 给了 `x y` 就只测那一个点（排障时最能复现用户那一格）；
//! - `--dump` 改成整棵树 BFS 打印，用来看 DOM 到底挂在哪条分支下面。
//!
//! 注意：与 `uia-probe` 一样是**排障探针**，不遵守「单文件 ≤300 行」的源码约定。
//! 实测结论记在 `docs/uia-probe.md` 第七轮。
//!
//! **改 `src/overlay/uia/drill.rs` 时必须同步改这里的 `dig`**：探针靠复制那段逻辑来复现
//! 真实行为，两边不同步时探针会给出假绿灯（issue #269 就是这么漏掉 Edge 问题的：
//! 探针少了「与窗口等大就停止下钻」那一行，于是探针一直能钻到底、而真实截图不能）。

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::UI::Accessibility::{
    AutomationElementMode_Full, CUIAutomation, IUIAutomation, IUIAutomationCacheRequest, IUIAutomationElement,
    IUIAutomationTreeWalker, TreeScope, TreeScope_Children, TreeScope_Element, UIA_BoundingRectanglePropertyId,
    UIA_ClassNamePropertyId, UIA_ControlTypePropertyId, UIA_IsOffscreenPropertyId, UIA_NamePropertyId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GW_HWNDNEXT, GetClassNameW, GetCursorPos, GetTopWindow, GetWindow, GetWindowTextW, IsIconic, IsWindowVisible,
};

/// 向下最多钻几层。与 `overlay::uia::worker::MAX_DEPTH` 保持一致：
/// Chromium 到按钮级实测要 14–16 层（`BrowserRootView → … → Document → … → button`）。
const MAX_DEPTH: usize = 16;
/// 一次查询最多发起几次跨进程取子元素调用（与 `drill.rs` 同步；按层批量预取后
/// 一层只需 1 次，不再按元素个数计）。
const NODE_BUDGET: usize = 400;
/// 面积并列时最多试几个兄弟分支（见 `dig`：只为避开同尺寸的合成层）。
const TIE_TRIES: usize = 4;

/// 标题栏并集与 `TITLEBAR_CONTROL_TYPE` 直接复用生产代码（issue #288）：bin crate 没有 lib 目标
/// 可供 example 引用，所以用 `#[path]` 把同一份文件拉进来——不再像以前那样手抄一份、靠注释
/// 要求两边同步（issue #269 曾因此给过假绿灯）。
#[path = "../src/overlay/uia/titlebar.rs"]
mod titlebar;
use titlebar::{TITLEBAR_CONTROL_TYPE, titlebar_union};

fn info_rect(el: &IUIAutomationElement) -> Option<(i32, i32, i32, i32)> {
    info_of(el).map(|i| i.rect)
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let dump = args.iter().any(|a| a == "--dump");
    args.retain(|a| a != "--dump");
    let needle = args.first().cloned().unwrap_or_else(|| "Chrome_WidgetWin".into());
    let title_needle = args.get(1).cloned().unwrap_or_default();
    let fixed: Option<(i32, i32)> = match (args.get(2), args.get(3)) {
        (Some(x), Some(y)) => match (x.parse(), y.parse()) {
            (Ok(x), Ok(y)) => Some((x, y)),
            _ => None,
        },
        _ => None,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let uia: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.expect("CoCreateInstance");
    let cache = build_cache(&uia).expect("CreateCacheRequest");
    let kids_cache = build_kids_cache(&uia).expect("CreateCacheRequest(kids)");
    let walker = unsafe { uia.ControlViewWalker() }.expect("ControlViewWalker");

    let Some(top) = find_window(&needle, &title_needle) else {
        println!("没找到类名含 {needle}、标题含 {title_needle} 的可见窗口");
        return;
    };
    let Some(frame) = dwm_frame(top) else {
        println!("拿不到窗口的 DWM 扩展边框");
        return;
    };
    println!(
        "窗口 {} '{}' {}x{}@{},{}",
        class_of(top),
        title_of(top),
        frame.2,
        frame.3,
        frame.0,
        frame.1
    );

    if dump {
        dump_tree(&uia, &cache, &walker, top);
        return;
    }

    let mut points: Vec<(i32, i32)> = Vec::new();
    if let Some(p) = fixed {
        points.push(p);
    } else {
        let mut cur = POINT::default();
        if unsafe { GetCursorPos(&mut cur) }.is_ok() {
            points.push((cur.x, cur.y));
        }
        for (ix, iy) in [(3, 4), (5, 5), (4, 7)] {
            points.push((frame.0 + frame.2 * ix / 8, frame.1 + frame.3 * iy / 8));
        }
    }
    for (x, y) in points {
        println!("---- 点 ({x},{y}) ----");
        let t0 = std::time::Instant::now();
        let path = dig(&uia, &cache, &kids_cache, top, (x, y), frame);
        let ms = t0.elapsed().as_millis();
        if path.is_empty() {
            println!("  0 层（该窗口没有可用的子元素）耗时 {ms}ms");
            continue;
        }
        println!("  {} 层，耗时 {ms}ms", path.len());
        for (i, info) in path.iter().enumerate() {
            println!(
                "    L{:<2} ct={:<6} off={} {}x{}@{},{} class='{}' name='{}'",
                i,
                info.ct,
                info.offscreen as u8,
                info.rect.2,
                info.rect.3,
                info.rect.0,
                info.rect.1,
                truncate(&info.class, 40),
                truncate(&info.name, 36)
            );
        }
    }
}

/// 与 `overlay::uia::worker::query` 同路径的向下钻取，返回「由浅到深」的层级矩形。
///
/// 按层批量预取（issue #286）：每层用 `BuildUpdatedCache(Element|Children)` 一次取回
/// 整层子元素，替代逐兄弟 `GetNextSiblingElementBuildCache`。
fn dig(
    uia: &IUIAutomation,
    cache: &IUIAutomationCacheRequest,
    kids_cache: &IUIAutomationCacheRequest,
    hwnd: HWND,
    point: (i32, i32),
    frame: (i32, i32, i32, i32),
) -> Vec<Info> {
    let Ok(root) = (unsafe { uia.ElementFromHandleBuildCache(hwnd, cache) }) else {
        return Vec::new();
    };
    let mut path = Vec::new();
    let mut cur = root;
    let mut budget = NODE_BUDGET;
    let mut preloaded: Option<Vec<IUIAutomationElement>> = None;
    for _ in 0..MAX_DEPTH {
        let cands = candidates(kids_cache, &cur, point, &mut budget, preloaded.take());
        if cands.is_empty() {
            break;
        }
        let Some((child, mut info, kids)) = pick(kids_cache, cands, &mut budget) else {
            break;
        };
        // 标题栏（issue #288，与 `overlay::uia::cache::child_at` 同步）：Win11 标题栏矩形
        // 不含左上角系统图标（图标是独立子元素、矩形在容器之外），取该层时与直接子元素
        // 求并集回到完整宽度。
        if info.ct == TITLEBAR_CONTROL_TYPE
            && let Some(ks) = &kids
        {
            info.rect = titlebar_union(info.rect, ks.iter().filter_map(info_rect), frame);
        }
        let Some(clipped) = clip(info.rect, frame) else {
            break;
        };
        // 与窗口**等大**的层选了也等于整窗，不记进层级；但**不能停**（见 ADR 0056：
        // Edge 最大化时 `NonClientView` / `BrowserView` 与 DWM 边框完全等大，一路等大到底
        // 才到 `Document`）。探针必须与 `worker::query` 同步，否则会给假绿灯——
        // 上一版就是这样漏掉 Edge 问题的。
        if clipped.2 < frame.2 || clipped.3 < frame.3 {
            path.push(Info { rect: clipped, ..info });
        }
        cur = child;
        preloaded = kids;
    }
    path
}

/// 从「含光标、面积升序」的候选里挑一个：**只在面积最小的一组里**挑能继续下钻的那个，
/// 都不行就取第一个（面积最小那个）。不跨组回退——那会把「更细」换成「更粗」。
/// 返回选中元素、信息、已取过的它的子元素（留给下一层复用）。
fn pick(
    kids_cache: &IUIAutomationCacheRequest,
    cands: Vec<(IUIAutomationElement, Info)>,
    budget: &mut usize,
) -> Option<(IUIAutomationElement, Info, Option<Vec<IUIAutomationElement>>)> {
    let min_area = cands.first().map(|(_, i)| i.area())?;
    // 已按面积升序：等面积的必然相邻；同面积的合成层最多一两个，故只试前几个
    let tied: Vec<(IUIAutomationElement, Info)> = cands
        .into_iter()
        .take_while(|(_, i)| i.area() == min_area)
        .take(TIE_TRIES)
        .collect();
    if tied.is_empty() {
        return None;
    }
    for (el, info) in &tied {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let kids = cached_children(el, kids_cache);
        if !kids.is_empty() {
            return Some((el.clone(), info.clone_info(), Some(kids)));
        }
    }
    let first = tied.into_iter().next()?;
    Some((first.0, first.1, None))
}

/// 一次取回整层子元素（与 `drill::cached_children` 同步）。
fn cached_children(parent: &IUIAutomationElement, kids_cache: &IUIAutomationCacheRequest) -> Vec<IUIAutomationElement> {
    let updated = match unsafe { parent.BuildUpdatedCache(kids_cache) } {
        Ok(u) => u,
        Err(_) => return Vec::new(),
    };
    // 没有子元素时返回空指针（`code == 0` 的 Err），当作空列表
    let arr = match unsafe { updated.GetCachedChildren() } {
        Ok(a) => a,
        Err(e) if e.code().0 == 0 => return Vec::new(),
        Err(_) => return Vec::new(),
    };
    let n = unsafe { arr.Length() }.unwrap_or(0).max(0) as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        if let Ok(el) = unsafe { arr.GetElement(i as i32) } {
            out.push(el);
        }
    }
    out
}

/// 直接子元素里「含光标」的全部候选，按面积升序。
fn candidates(
    kids_cache: &IUIAutomationCacheRequest,
    parent: &IUIAutomationElement,
    point: (i32, i32),
    budget: &mut usize,
    preloaded: Option<Vec<IUIAutomationElement>>,
) -> Vec<(IUIAutomationElement, Info)> {
    let mut out: Vec<(IUIAutomationElement, Info)> = Vec::new();
    let children = match preloaded {
        Some(c) => c,
        None => {
            if *budget == 0 {
                return Vec::new();
            }
            *budget -= 1;
            cached_children(parent, kids_cache)
        }
    };
    for child in children {
        // 离屏 / 隐藏节点不参与候选（issue #285）；与 `drill.rs` 同步
        if !is_offscreen(&child)
            && let Some(info) = info_of(&child)
            && contains(info.rect, point)
        {
            out.push((child, info));
        }
    }
    out.sort_by_key(|(_, i)| i.area());
    out
}

struct Info {
    ct: i32,
    class: String,
    name: String,
    rect: (i32, i32, i32, i32),
    /// `IsOffscreen`（issue #285 验证用）：`--dump` 时看原始值，下钻时与 `drill.rs` 一致地过滤。
    offscreen: bool,
}

impl Info {
    fn area(&self) -> i64 {
        self.rect.2 as i64 * self.rect.3 as i64
    }

    fn clone_info(&self) -> Info {
        Info {
            ct: self.ct,
            class: self.class.clone(),
            name: self.name.clone(),
            rect: self.rect,
            offscreen: self.offscreen,
        }
    }
}

fn is_offscreen(el: &IUIAutomationElement) -> bool {
    unsafe { el.CachedIsOffscreen().map(|v| v.as_bool()).unwrap_or(false) }
}

fn info_of(el: &IUIAutomationElement) -> Option<Info> {
    unsafe {
        let rc: RECT = el.CachedBoundingRectangle().ok()?;
        Some(Info {
            ct: el.CachedControlType().map(|t| t.0).unwrap_or(-1),
            class: el.CachedClassName().map(|s| s.to_string()).unwrap_or_default(),
            name: el.CachedName().map(|s| s.to_string()).unwrap_or_default(),
            rect: (rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top),
            offscreen: is_offscreen(el),
        })
    }
}

/// 整棵树 BFS 打印（`--dump`）：看清 DOM 挂在窗口树的哪条分支下。
fn dump_tree(uia: &IUIAutomation, cache: &IUIAutomationCacheRequest, walker: &IUIAutomationTreeWalker, hwnd: HWND) {
    const MAX_DEPTH: usize = 14;
    const MAX_NODES: usize = 4000;
    let Ok(root) = (unsafe { uia.ElementFromHandleBuildCache(hwnd, cache) }) else {
        println!("根元素失败");
        return;
    };
    let mut stack: Vec<(IUIAutomationElement, usize)> = vec![(root, 0)];
    let mut seen = 0usize;
    while let Some((el, depth)) = stack.pop() {
        if seen >= MAX_NODES || depth > MAX_DEPTH {
            break;
        }
        seen += 1;
        if let Some(i) = info_of(&el) {
            println!(
                "{}D{:<2} ct={:<6} off={} {}x{}@{},{} class='{}' name='{}'",
                "  ".repeat(depth),
                depth,
                i.ct,
                i.offscreen as u8,
                i.rect.2,
                i.rect.3,
                i.rect.0,
                i.rect.1,
                truncate(&i.class, 36),
                truncate(&i.name, 40)
            );
        }
        if depth == MAX_DEPTH {
            continue;
        }
        let mut kids = Vec::new();
        if let Ok(mut child) = unsafe { walker.GetFirstChildElementBuildCache(&el, cache) } {
            loop {
                kids.push(child.clone());
                match unsafe { walker.GetNextSiblingElementBuildCache(&child, cache) } {
                    Ok(n) => child = n,
                    Err(_) => break,
                }
                if kids.len() > 80 {
                    break;
                }
            }
        }
        for k in kids.into_iter().rev() {
            stack.push((k, depth + 1));
        }
    }
    println!("（共 {seen} 节点）");
}

fn build_cache(uia: &IUIAutomation) -> Option<IUIAutomationCacheRequest> {
    unsafe {
        let c = uia.CreateCacheRequest().ok()?;
        for prop in [
            UIA_BoundingRectanglePropertyId,
            UIA_ControlTypePropertyId,
            UIA_NamePropertyId,
            UIA_ClassNamePropertyId,
            UIA_IsOffscreenPropertyId,
        ] {
            let _ = c.AddProperty(prop);
        }
        // 必须是 `Full`：`None` 模式下元素不保留 underlying element，树导航会报「无效指针」
        let _ = c.SetAutomationElementMode(AutomationElementMode_Full);
        let _ = c.SetTreeFilter(&uia.CreateTrueCondition().ok()?);
        Some(c)
    }
}

/// 按层批量预取（issue #286）：一次 `BuildUpdatedCache` 拿回当前节点的**全部直接子元素**属性，
/// 取代逐兄弟 `GetNextSiblingElementBuildCache`（每个兄弟一次跨进程调用）。
fn build_kids_cache(uia: &IUIAutomation) -> Option<IUIAutomationCacheRequest> {
    unsafe {
        let c = uia.CreateCacheRequest().ok()?;
        for prop in [
            UIA_BoundingRectanglePropertyId,
            UIA_ControlTypePropertyId,
            UIA_NamePropertyId,
            UIA_ClassNamePropertyId,
            UIA_IsOffscreenPropertyId,
        ] {
            let _ = c.AddProperty(prop);
        }
        let _ = c.SetAutomationElementMode(AutomationElementMode_Full);
        // 与 `ControlViewWalker` 用同一套筛选，否则会多出 RawView 里才有的节点
        let _ = c.SetTreeFilter(&uia.ControlViewCondition().ok()?);
        let _ = c.SetTreeScope(TreeScope(TreeScope_Element.0 | TreeScope_Children.0));
        Some(c)
    }
}

fn find_window(needle: &str, title_needle: &str) -> Option<HWND> {
    let mut hwnd = unsafe { GetTopWindow(None) }.ok()?;
    while !hwnd.is_invalid() {
        if class_of(hwnd).contains(needle)
            && title_of(hwnd).contains(title_needle)
            && unsafe { IsWindowVisible(hwnd).as_bool() }
            && !unsafe { IsIconic(hwnd).as_bool() }
        {
            return Some(hwnd);
        }
        hwnd = unsafe { GetWindow(hwnd, GW_HWNDNEXT) }.ok()?;
    }
    None
}

fn dwm_frame(h: HWND) -> Option<(i32, i32, i32, i32)> {
    let mut rc = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rc).cast(),
            size_of::<RECT>() as u32,
        )
    }
    .ok()?;
    let (w, ht) = (rc.right - rc.left, rc.bottom - rc.top);
    (w > 0 && ht > 0).then_some((rc.left, rc.top, w, ht))
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn title_of(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn contains((x, y, w, h): (i32, i32, i32, i32), (px, py): (i32, i32)) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}

fn clip(r: (i32, i32, i32, i32), f: (i32, i32, i32, i32)) -> Option<(i32, i32, i32, i32)> {
    let x0 = r.0.max(f.0);
    let y0 = r.1.max(f.1);
    let x1 = (r.0 + r.2).min(f.0 + f.2);
    let y1 = (r.1 + r.3).min(f.1 + f.3);
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
}

fn truncate(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
