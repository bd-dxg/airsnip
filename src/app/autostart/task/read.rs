// SPDX-License-Identifier: GPL-3.0-only
//! 任务计划状态的读取与映射（SYS-4）：`ITaskService` 链与 `classify` 纯函数，
//! 从父模块拆出——那里只留对外入口、COM 初始化守卫、错误分流与 `schtasks` 写入。

use super::{AutostartState, on_error, unquote};

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::TaskScheduler::{
    IActionCollection, IExecAction, IRegisteredTask, ITaskDefinition, ITaskService, TASK_ACTION_EXEC, TASK_ACTION_TYPE,
    TASK_STATE, TASK_STATE_DISABLED, TASK_STATE_UNKNOWN, TASK_TRIGGER_LOGON, TASK_TRIGGER_TYPE2, TaskScheduler,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, Interface};

/// `ITaskService` → 根文件夹 → 按名字取任务。
pub(super) fn open_task(name: &str) -> windows::core::Result<IRegisteredTask> {
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        // 四个空 VARIANT = 连本机、当前账户
        let empty = VARIANT::default();
        service.Connect(&empty, &empty, &empty, &empty)?;
        let root = service.GetFolder(&BSTR::from("\\"))?;
        root.GetTask(&BSTR::from(name))
    }
}

/// `IRegisteredTask::State` / `Enabled` + 触发器 / 启动命令 → 用户视角的状态
/// （纯函数，便于单测）。
///
/// **「被禁用」按 `Enabled` 判，不按 `State` 猜**：`State` 只在 `TASK_STATE_DISABLED`
/// 一个取值上代表「任务被关掉」，其余取值（`READY` / `RUNNING` / `QUEUED`，以及
/// **`UNKNOWN`**）都只是运行态。`UNKNOWN` 的文档定义是 "The state of the task is
/// unknown."——它不是「启用」，拿不到就得不了结论，所以启用/禁用这个维度只认 `Enabled`。
pub(super) fn classify(
    state: TASK_STATE,
    enabled: bool,
    command: &str,
    has_logon: bool,
    expected_exe: &str,
) -> AutostartState {
    if !enabled || state == TASK_STATE_DISABLED {
        return AutostartState::Disabled;
    }
    if state == TASK_STATE_UNKNOWN {
        // 启用但没有运行态：不假装知道「就绪」还是「还没跑过」
        return AutostartState::Unknown(crate::i18n::SettingsKey::AutostartStateQueryFailed.text().to_string());
    }
    // 有任务但没有可用的启动命令：结构不认识，别硬猜
    if command.is_empty() {
        return AutostartState::Unknown(crate::i18n::SettingsKey::AutostartStateNoCommand.text().to_string());
    }
    if !has_logon {
        return AutostartState::NoLogonTrigger;
    }
    // 路径比较不区分大小写（Windows 路径），但要完整相等——
    // 只比文件名会漏掉「同名 exe 在不同目录」的经典情形。
    if command.eq_ignore_ascii_case(expected_exe) {
        AutostartState::Ok
    } else {
        AutostartState::PathMismatch {
            expected: expected_exe.to_string(),
            actual: command.to_string(),
        }
    }
}

/// 取「启动命令」与「有没有登录时触发器」。
///
/// 返回 `Err(状态)` 表示这两项拿不到（原因已经成句，调用方直接上抛）。
pub(super) fn inspect(task: &IRegisteredTask) -> Result<(String, bool), AutostartState> {
    let def = unsafe { task.Definition() }.map_err(|e| on_error(&e))?;
    // 接口本身读不出来 = 拿不到（on_error）；读得到但里面没有 exec = 结构不认识（空串，
    // 由 classify 判 Unknown），两种不能混成一回事
    let command = exec_command(&def).map_err(|e| on_error(&e))?;
    let has_logon = logon_trigger(&def).map_err(|e| on_error(&e))?;
    Ok((command, has_logon))
}

/// 任务里第一个可执行的启动命令（已去掉首尾引号与空白）。
///
/// 「没有 exec 类型的 action」给空串（由 [`classify`] 判成 `Unknown`），
/// 但**有 action 却读失败要上抛**——两者都报「没有可用的启动命令」的话，
/// 用户会拿这条去任务计划程序里对，然后发现明明有命令，排障方向直接跑偏。
fn exec_command(def: &ITaskDefinition) -> windows::core::Result<String> {
    let actions = unsafe { def.Actions() }?;
    let mut count = 0i32;
    unsafe { actions.Count(&mut count) }?;
    let mut first_error: Option<windows::core::Error> = None;
    for index in 1..=count {
        match try_one_exec(&actions, index) {
            Ok(Some(path)) => return Ok(path),
            Ok(None) => {}
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    match first_error {
        Some(e) => Err(e),
        None => Ok(String::new()),
    }
}

/// 读第 `index` 个 action 的启动命令。
///
/// `Ok(None)` = 这个 action 不是 exec 类型、或它的命令为空（继续看下一个）；
/// `Err` = 接口调用失败。
fn try_one_exec(actions: &IActionCollection, index: i32) -> windows::core::Result<Option<String>> {
    let action = unsafe { actions.get_Item(index) }?;
    let mut kind = TASK_ACTION_TYPE::default();
    unsafe { action.Type(&mut kind) }?;
    if kind != TASK_ACTION_EXEC {
        return Ok(None);
    }
    // 只有 exec 任务有 Path；类型不对时 QueryInterface 会失败
    let exec = action.cast::<IExecAction>()?;
    let mut path = BSTR::new();
    unsafe { exec.Path(&mut path) }?;
    let path = unquote(path.to_string().trim());
    Ok(if path.is_empty() { None } else { Some(path) })
}

/// 任务里有没有「登录时」触发器。
fn logon_trigger(def: &ITaskDefinition) -> windows::core::Result<bool> {
    let triggers = unsafe { def.Triggers() }?;
    let mut count = 0i32;
    unsafe { triggers.Count(&mut count) }?;
    for index in 1..=count {
        let Ok(trigger) = (unsafe { triggers.get_Item(index) }) else {
            continue;
        };
        let mut kind = TASK_TRIGGER_TYPE2::default();
        if unsafe { trigger.Type(&mut kind) }.is_ok() && kind == TASK_TRIGGER_LOGON {
            return Ok(true);
        }
    }
    Ok(false)
}
