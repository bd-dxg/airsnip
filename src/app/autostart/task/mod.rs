// SPDX-License-Identifier: GPL-3.0-only
//! 任务计划状态查询与 `schtasks` 调用（SYS-4）：从父模块拆出，
//! 父模块只留状态枚举与对外入口。
//!
//! **查询走 Task Scheduler COM API**（`ITaskService` → `GetFolder` → `GetTask` →
//! `IRegisteredTask::State`），不读 `%SystemRoot%\System32\Tasks\<任务名>` 再解析 XML：
//! 那条路依赖两个未文档化的东西 —— 任务文件的磁盘布局，以及 `<Enabled>` 出现在哪
//! （真实文件里有两处：`<LogonTrigger>/<Enabled>` 在前、`<Settings>/<Enabled>` 在后，
//! 取错就把「任务被禁用」判成启用）。COM 的 `State` 直接给 `TASK_STATE_DISABLED` /
//! `TASK_STATE_READY`，不依赖文本，也没有这个歧义。
//!
//! 仍然只有**写入**走 `schtasks.exe`：建 / 删的成功与否由退出码就能判断，
//! 结果的真实性由调用方的回读验证（`query()`）负责。
//!
//! 本文件只留对外入口、COM 初始化守卫、错误分流与 `schtasks` 写入；
//! COM 读取链与 `classify` 在 `read`。

use super::AutostartState;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::TaskScheduler::TASK_STATE_DISABLED;

mod read;
use read::{classify, inspect, open_task};

/// 任务计划名称：既是 `schtasks /TN` 的参数，也是 COM 里的任务路径
/// （根文件夹 `\` 下的一项）。
///
/// **只能定义一份**：两处字面量不同步会导致「建的任务和查的任务不是同一个」。
pub(super) const TASK_NAME: &str = "airsnip";

/// 查询开机自启的真实状态（SYS-4 / issue #242）。
///
/// 拿不到真实状态时报 `Unknown`（原因写清楚），**不假装知道**：
/// 标准用户下 `Connect` 可能被拒，系统策略也可能禁用任务计划服务。
pub(super) fn query() -> AutostartState {
    query_named(TASK_NAME)
}

/// 按任务名查状态（`TASK_NAME` 之外的名字只给测试用：真实的 HRESULT 分流
/// 只能在真机上验证，凭空造一份错误码就等于自己发明前提）。
fn query_named(name: &str) -> AutostartState {
    // 路径拿不到（过长被截断）时直接报 Unknown：否则 `classify` 会给出
    // `expected: ""` 的路径失效，弹框里后半句是空的。与 `set_autostart` 同一口径。
    let expected_exe = exe_path();
    if expected_exe.is_empty() {
        return AutostartState::Unknown(crate::i18n::SettingsKey::AutostartStateNoExePath.text().to_string());
    }
    let _com = ComGuard::new();
    let task = match open_task(name) {
        Ok(t) => t,
        Err(e) => return on_error(&e),
    };
    // 先问 State + Enabled：被禁用就不必再查触发器与启动命令（省两次跨进程往返）。
    // `Enabled()` 不能省：`State` 可能给 `TASK_STATE_UNKNOWN`（「不知道」），
    // 而配置态的启用/禁用从不含糊。
    let state = match unsafe { task.State() } {
        Ok(s) => s,
        Err(e) => return on_error(&e),
    };
    let enabled = match unsafe { task.Enabled() } {
        Ok(v) => v.as_bool(),
        // 禁用状态已经确定的，不必因为 Enabled 读失败改口说 Unknown
        Err(_) if state == TASK_STATE_DISABLED => false,
        Err(e) => return on_error(&e),
    };
    if !enabled {
        return AutostartState::Disabled;
    }
    let (command, has_logon) = match inspect(&task) {
        Ok(pair) => pair,
        Err(state) => return state,
    };
    classify(state, enabled, &command, has_logon, &expected_exe)
}

/// COM 初始化守卫：`RPC_E_CHANGED_MODE` 表示线程已按其它模式初始化，不重复反初始化。
struct ComGuard {
    uninit: bool,
}

impl ComGuard {
    fn new() -> Self {
        // **STA**，与 `app/filedlg` 同一套（那边用通用文件对话框，文档要求 UI 线程为 STA），
        // 且 `query()` 的调用点全在主线程（开面板、切开关、「我要反馈」）——UI 线程按 STA 初始化。
        //
        // 注：本守卫是**配对**的（drop 里 `CoUninitialize`），所以即便先前用过 MTA，
        // 这里也能正常拿到 STA（实测）。换成 STA 不是修正某个 bug，是让同一线程上的
        // 两个 COM 消费方用同一个模型：将来若有人改掉这里的配对释放，也不会静默把
        // 文件对话框留在错误的公寓里。
        //
        // 不要改成 MTA（`overlay/uia/worker.rs` 用 MTA 是因为那是独立线程且调用会阻塞
        // 10 秒，本模块两个前提都不成立）。
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self { uninit: hr.is_ok() }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.uninit {
            unsafe { CoUninitialize() };
        }
    }
}

/// 错误分流：**任务不存在**才判「没开自启」，其余一律「拿不到」。
///
/// `schtasks /Create` 建出来的任务不存在时 COM 给的是
/// `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)`；`Connect` 被拒（标准用户、
/// 策略禁用服务）落到默认分支，报 `Unknown` 而不是 `NotSet`——后者会让开关
/// 显示成「关」，用户以为只是没开。
fn on_error(e: &windows::core::Error) -> AutostartState {
    let code = e.code();
    if code == ERROR_FILE_NOT_FOUND.to_hresult() || code == ERROR_PATH_NOT_FOUND.to_hresult() {
        return AutostartState::NotSet;
    }
    // 日志（`AIRSNIP_DEBUG`）：不进用户视野，与仓库其它调试输出同一口径
    debug(&format!("task query failed: {}", e.message()));
    AutostartState::Unknown(crate::i18n::SettingsKey::AutostartStateQueryFailed.text().to_string())
}

/// 去掉一层首尾引号（`schtasks /TR "\"C:\x.exe\""` 存进去带引号）。
fn unquote(s: &str) -> String {
    s.strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(s)
        .to_string()
}

/// `AIRSNIP_DEBUG=1` 时打一行（查询失败原因多半是权限 / 策略，排障需要原文）。
fn debug(msg: &str) {
    if std::env::var_os("AIRSNIP_DEBUG").is_some() {
        eprintln!("[airsnip] autostart {msg}");
    }
}

/// 调用 `schtasks.exe` 执行建 / 删，返回是否成功。
///
/// 只在**写入**时用：成功与否由退出码就能判断（建不出任务一定非 0），
/// 不需要读 stdout。结果的真实性由调用方的回读验证负责（`query()`）。
pub(super) fn run_schtasks(args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("schtasks")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// 当前可执行文件路径（带引号，供 `/TR`）。
pub(super) fn exe_path_quoted() -> String {
    format!("\"{}\"", exe_path())
}

/// 当前可执行文件完整路径（不带引号）。
///
/// `GetModuleFileNameW` 在缓冲区不够时会返回缓冲区大小并置
/// `ERROR_INSUFFICIENT_BUFFER`，此时路径是被截断的——截断的路径写进任务后
/// 会被判成「路径失效」，而且重开自启也没用。这里按返回的宽字符数是否
/// 达到缓冲区容量来判断，截断时给空串（调用方会走到 `Unknown`，不会静默写坏）。
pub(super) fn exe_path() -> String {
    const CAP: usize = 1024;
    unsafe {
        let mut buf = [0u16; CAP];
        let len = GetModuleFileNameW(None, &mut buf) as usize;
        if len == 0 || len >= CAP {
            // 取不到，或缓冲区装不下（路径异常长）：不猜
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len])
    }
}

#[cfg(test)]
mod tests;
