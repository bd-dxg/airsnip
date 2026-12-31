// SPDX-License-Identifier: GPL-3.0-only
//! 长截图（LNG-1/3/4/5/6/7/10/11）：框选滚动视口 → 用户手动滚动 → 条带拼接 → 输出。
//!
//! 模块分工：`stitch` 条带匹配纯函数、`rows` 行缓冲画布、`engine` 拼接状态机、
//! `session` 会话状态机、`window` 执行窗口、`state` 执行窗口运行时状态、`hotkeys` 全局热键、
//! `bar` 状态条绘制、`present` 上屏、`preview` 拼接结果预览窗。

mod bar;
mod border;
// 日志目录给设置面板的「打开日志文件夹」用（SYS-9 / ADR 0046），故对外可见
pub(crate) mod debug;
mod engine;
mod events;
mod hotkeys;
mod present;
mod preview;
mod rows;
mod session;
mod state;
mod stitch;
mod tip;
mod window;

use windows::Win32::Foundation::HINSTANCE;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK};

/// 调试日志用的相对时间戳（毫秒，从本模块首调用起算）。
pub(crate) fn window_start_ms() -> u128 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis()
}

/// 后台线程里的错误框挂到主窗口上：不挂 owner 的 `MessageBoxW` 是一个无主窗口，
/// 既不置前也关不掉（长截图窗口已关，屏上干看着一个不知道从哪冒出来的框）。
fn main_owner() -> Option<windows::Win32::Foundation::HWND> {
    crate::app::main_window()
}

/// 长截图主流程：创建执行窗口阻塞运行，完成后复制到剪贴板并保存。
/// 保存目标（ADR 0070）：用户点过「另存为」则写到所选路径；否则（含点了「快存」与直接「完成」）
/// 按设置里的 `[quick_save]` 模板 / 格式 / 同名策略落盘——不再固定写 `Pictures\airsnip`。
/// 点「完成」时同时复制到剪贴板（OUT-1）；「快存」路径由 `[quick_save] also_copy` 决定。
/// 用户点「贴图」（或按贴图键）：只把拼接结果交给主窗口贴图，不复制不落盘（issue #303）。
pub fn run(
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    hinstance: HINSTANCE,
    max_height: u32,
    palette: &'static crate::theme::Palette,
    ui_scale: crate::settings::UiScale,
    save: crate::settings::SavePrefs,
    pin_key: u32,
) {
    // 快速保存配置：外层输出线程要用（ADR 0070），先取出来再 move 进闭包。
    // `window::run` 另需完整的 `SavePrefs`（另存为对话框用 name_style / last_dir / last_ext），
    // 故传 clone：几个 String + 一个小结构体，克隆代价远小于拆分参数表。
    let quick_cfg = save.quick.clone();
    let Some(outcome) = window::run(x, y, w, h, hinstance, max_height, palette, ui_scale, save, pin_key) else {
        return; // 取消或失败（窗口内已提示）
    };
    let window::Outcome {
        pixmap,
        save_as,
        pin,
        quick_save,
    } = outcome;
    // 贴图：定位按视口原位置（屏幕坐标，贴图位置设“屏幕中间”时由 place 忽略）。
    // 主窗口不在（退出中）时不静默丢掉：落到下面的复制 + 保存路径。
    if pin && let Some(main) = main_owner() {
        crate::pin::send_to_main(&pixmap, main, (x, y));
        return;
    }
    // 输出：复制 + 保存（与普通截图 Enter / Ctrl+S 行为一致，OUT-1/OUT-2）
    // 错误文案与覆盖层共用（`OverlayKey::OutputCopyFailed` / `OutputSaveFailed`），
    // 同一件事不维护两份译文。
    std::thread::spawn(move || {
        // 要不要进剪贴板（ADR 0070）：「完成」总是复制（OUT-1，与改造前一致）；
        // 「快存」默认只在用户勾了 `[quick_save] also_copy` 时才复制（与覆盖层 `Alt+S` 同一口径）。
        let want_copy = !quick_save || quick_cfg.also_copy;
        if want_copy && let Err(e) = crate::output::copy_to_clipboard(&pixmap) {
            let text = crate::i18n::fill(
                crate::i18n::OverlayKey::OutputCopyFailed.text(),
                &[("e", &e.to_string())],
            );
            crate::app::message_box(main_owner(), &text, MB_OK | MB_ICONERROR);
        }
        // 另存为：用户已选好路径与格式，不再额外往模板目录写一份
        match save_as {
            Some(path) => {
                if let Err(e) = crate::output::save_file(&pixmap, &path) {
                    let text = crate::i18n::fill(
                        crate::i18n::OverlayKey::OutputSaveFailed.text(),
                        &[("e", &e.to_string())],
                    );
                    crate::app::message_box(main_owner(), &text, MB_OK | MB_ICONERROR);
                }
            }
            // 快存与「完成」的兜底落盘都走 `[quick_save]`（ADR 0070）：issue #317 的
            // 根因就是这里曾固定写 `default_save_dir + 时间戳.png`，设置里的保存位置不生效。
            // 复用 `save_quickly`（渲染 → 校验 → 同名策略 → 建目录 → 写盘），与覆盖层同一份实现。
            None => {
                let t = crate::output::quick::TimeParts::now();
                if let Err(e) = crate::output::quick::save_quickly(&pixmap, &quick_cfg, &t) {
                    let text = crate::i18n::fill(crate::i18n::OverlayKey::QuickSaveFailed.text(), &[("e", &e)]);
                    crate::app::message_box(main_owner(), &text, MB_OK | MB_ICONERROR);
                }
            }
        }
    });
}
