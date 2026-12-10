// SPDX-License-Identifier: GPL-3.0-only
//! 窗口吸附单测：查询节奏、三档亮度、脏区与尺寸提示。

use super::update::candidate_text_rect;
use super::*;
use crate::overlay::geometry::text_rect;
use crate::overlay::ui::Ui;

/// 控件级查询的触发节奏（ADR 0039 回归）：
/// ① 首帧预画只设窗口候选、不发请求，所以入窗口后必须补一次；
/// ② 同一窗口内**跨到另一个控件要重查**（旧实现「每窗口只查一次」导致切换控件很僵）；
/// ③ 光标在当前控件内部小范围移动不重查，否则每次鼠标移动都发请求。
#[test]
fn control_query_follows_the_cursor() {
    let mut s = Snap::default();
    let window = SelRect {
        x: 0,
        y: 0,
        w: 400,
        h: 300,
    };
    s.set_window(7, window);
    assert!(s.needs_query(10, 10), "刚换上窗口应补查一次");

    // 回包后候选收紧到一个小控件
    let control = SelRect {
        x: 8,
        y: 8,
        w: 40,
        h: 20,
    };
    let target = s.set_levels(vec![control]).expect("应给出新目标");
    s.set_candidate(target);
    s.mark_queried(20, 15);

    // 在控件内部小范围移动：不重查
    assert!(!s.needs_query(22, 16), "控件内部小移动不应刷请求");
    // 离开控件（跨到另一个控件）：立即重查
    assert!(s.needs_query(200, 150), "跨到别的控件必须重查");
    // 在控件内但走远了（大元素里要能继续细化）
    s.mark_queried(10, 10);
    assert!(s.needs_query(40, 10), "走远应重查");

    // 什么都没有的窗口（levels 空）：第一次不回包时仍按小步长补查，补够 `EMPTY_RETRY` 次才退回大步长
    let mut e = Snap::default();
    e.set_window(9, window);
    assert!(e.needs_query(10, 10), "刚换上窗口应补查一次");
    e.mark_queried(10, 10);
    assert!(e.needs_query(40, 10), "空结果尚未补够时小移动也要重查（issue #269）");
    while e.can_retry() {
        e.take_retry();
    }
    assert!(!e.needs_query(40, 10), "补够后小移动不应再重查，要退到 120px 步长");
    assert!(e.needs_query(200, 10), "走很远才再试一次");

    // 换窗口 → 重新可查
    s.set_window(8, window);
    assert!(s.needs_query(10, 10));
}

/// 空结果补查（issue #269）：浏览器要收到第一次 UIA 请求才建无障碍树，那一次常是空的，
/// 而用户悬停不动时不会有下一次鼠标移动——不补查就永远停在整块内容区。
/// 补查必须**有次数上限**（否则自绘程序每 120ms 白查一次），且拿到层级后计数清零。
///
/// 配额是「查一次才扣一次」（`can_retry` 只读不扣）：若先扣后发，而此刻 worker 正忙
/// （浏览器首次建树时最常见），两次配额就白白浪费在没发出去的请求上（ADR 0056）。
#[test]
fn empty_reply_retries_a_few_times_then_gives_up() {
    let win = SelRect {
        x: 0,
        y: 0,
        w: 400,
        h: 300,
    };
    let mut s = Snap::default();
    assert!(!s.can_retry(), "没有窗口候选时不应补查");
    s.set_window(7, win);

    // `can_retry` 只读：反复问不会耗掉配额
    for _ in 0..5 {
        assert!(s.can_retry(), "只读判断不应扣配额");
    }
    for i in 1..=EMPTY_RETRY {
        assert!(s.can_retry(), "第 {i} 次补查应放行");
        s.take_retry();
    }
    assert!(!s.can_retry(), "补到上限后不再无限重试");

    // 拿到层级后清零：下次真空了还能再补（滚到另一个页面）
    s.reset_retries();
    assert!(s.can_retry(), "拿到层级后应重新可补查");

    // 已经回包到控件层时不需要补查
    s.reset_retries();
    s.set_levels(vec![SelRect {
        x: 8,
        y: 8,
        w: 40,
        h: 20,
    }]);
    assert!(!s.can_retry(), "已经有控件层级时不应再补查");
}

/// 三档亮度（ADR 0039）：只有「控件比整窗细」才回贴原图成全亮；整窗一档必须留在半亮。
/// 写反则两种退化：全亮 → 最大化窗口下看不出覆盖层生效；不回贴 → 控件与窗口没有视觉层次。
#[test]
fn only_control_level_is_finer_than_window() {
    let win = SelRect {
        x: 0,
        y: 0,
        w: 400,
        h: 300,
    };
    let control = SelRect {
        x: 8,
        y: 8,
        w: 40,
        h: 20,
    };
    let mut s = Snap::default();
    s.set_window(7, win);
    assert!(!s.is_finer_than_window(), "刚换上窗口只有整窗一档（半亮）");

    s.set_levels(vec![control]);
    s.set_candidate(control);
    assert!(s.is_finer_than_window(), "下钻到控件后应回贴原图成全亮");

    // 滚轮爬到整窗：回到半亮档
    assert_eq!(s.climb(true), Some(win));
    s.set_candidate(win);
    assert!(!s.is_finer_than_window(), "爬回整窗必须回到半亮");
}

/// 换窗口 / 清空候选时要把旧窗口交出来整块重绘：否则它的半亮区会留在暗图上（ADR 0039）。
#[test]
fn window_changes_hand_back_old_window() {
    let a = SelRect {
        x: 0,
        y: 0,
        w: 400,
        h: 300,
    };
    let b = SelRect {
        x: 100,
        y: 100,
        w: 600,
        h: 400,
    };
    let mut s = Snap::default();
    s.set_window(1, a);
    assert_eq!(s.take_prev_window(), None, "首次没有旧窗口要重绘");

    s.set_window(2, b);
    assert_eq!(s.take_prev_window(), Some(a), "换窗口要把旧窗口整块改回暗");
    assert_eq!(s.take_prev_window(), None, "取过一次就清掉，不重复重绘");

    let (cand, win) = s.clear();
    assert_eq!(cand, Some(b), "清空时返回旧候选");
    assert_eq!(win, Some(b), "清空时返回旧窗口（半亮区要回暗）");
    assert_eq!(s.take_prev_window(), None, "`clear` 后不应再留下旧窗口");
}

/// 候选尺寸提示（ADR 0037）：贴底的整屏候选不能把提示画到屏幕外。
#[test]
fn candidate_hint_stays_on_screen() {
    let ui = Ui::from_scale(1.0);
    let (vw, vh) = (1920, 1080);

    // 整屏候选：`text_rect` 会把它放到 y = 屏高 + 8，必须夹回屏内
    let full = SelRect {
        x: 0,
        y: 0,
        w: vw,
        h: vh,
    };
    let r = candidate_text_rect(full, vw, vh, ui, None);
    assert!(r.y >= 0 && r.y + r.h <= vh, "提示应留在屏内：{r:?}");
    assert_eq!(
        r.x,
        text_rect(full, vw, vh, 0, ui, None).x,
        "横向沿用 `text_rect` 的贴边规则"
    );

    // 屏幕中部的普通窗口：与选区同一套避让（上方放得下就放上方，ADR 0036 后一直是这个规则）
    let win = SelRect {
        x: 200,
        y: 200,
        w: 600,
        h: 400,
    };
    let r = candidate_text_rect(win, vw, vh, ui, None);
    assert_eq!(r, text_rect(win, vw, vh, 0, ui, None), "放得下时不应改动位置");
    assert!(r.y + r.h <= win.y, "上方放得下时提示应在窗口上方：{r:?}");
    // 任务栏在底（ADR 0056）：提示不能落到 `rcWork` 下方那一截上
    let work = SelRect {
        x: 0,
        y: 0,
        w: vw,
        h: vh - 40,
    };
    let r = candidate_text_rect(full, vw, vh, ui, Some(work));
    assert!(r.y + r.h <= work.y + work.h, "提示越出工作区：{r:?} vs {work:?}");
}
