// SPDX-License-Identifier: GPL-3.0-only
//! 开机自启（SYS-4）：任务计划 ONLOGON + 与当前权限一致的最高执行级别（见 ADR 0003 / 0048）。
//! 用任务计划而不是 HKCU Run 键：需要提权的程序 Run 键启不起来。
//!
//! **不能只看 `schtasks` 退出码**（issue #242）：`/Create` 返回 0 只说明任务对象建出来了，
//! 不代表登录时会跑。三种「开关亮着但没自启」的真实情况都查得出来：
//! 1. 被安全软件禁用（360 / 火绒 / 管家会新建即禁用）→ `State` 是 `TASK_STATE_DISABLED`；
//! 2. 路径已失效（程序挪过位置 / 从 zip 重解压到别处）→ 启动命令与实际 exe 不符；
//! 3. 任务本身没建成功（权限不足等）→ `GetTask` 报「任务不存在」。
//!
//! 查询走 **Task Scheduler COM API**（`ITaskService::GetTask` + `IRegisteredTask::State`），
//! 既不解析 `schtasks` 的命令行输出（错误串会本地化），也不读任务计划在磁盘上的 XML
//! 文件（布局与 `<Enabled>` 的位置都是未文档化的，取错会把「被禁用」判成启用）。
//! 细节见 `task`。

mod task;

use task::{TASK_NAME, exe_path, exe_path_quoted, run_schtasks};

/// 开机自启的实际状态（不是「用户开关记录成什么」，而是「任务计划真实长什么样」）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutostartState {
    /// 没有这个任务。
    NotSet,
    /// 任务存在且就绪，路径与当前 exe 一致——这是唯一真正会自启的状态。
    Ok,
    /// 任务存在但被禁用（多为安全软件所为，或用户在任务计划程序里手动禁用）。
    Disabled,
    /// 任务存在、启用，但记的是另一个路径（程序挪过位置 / 从 zip 重解压到别处）。
    PathMismatch { expected: String, actual: String },
    /// 有任务、也启用，但没有「登录时」触发器。
    NoLogonTrigger,
    /// 拿不到真实状态（权限不足 / 任务计划服务不可用 / 任务结构不认识），不假装知道。
    Unknown(String),
}

impl AutostartState {
    /// 用户视角的开关该显示为开吗：只有真的会自启才算开。
    ///
    /// 早先是「任务存在即开」，于是被禁用 / 路径失效的任务也让开关亮着，
    /// 用户看到「已开启」却等不到自启（issue #242）。
    pub fn shows_enabled(&self) -> bool {
        matches!(self, Self::Ok)
    }

    /// 给反馈文本与提示框用的一行描述（SYS-4 / issue #242）。
    ///
    /// 走语言表（ADR 0047）：这些文字既进反馈文本、也进设置面板的告警框，
    /// 属于用户可见文案。只有技术标识（路径）不翻译。
    pub fn describe(&self) -> String {
        use crate::i18n::{SettingsKey as K, fill};
        match self {
            Self::NotSet => K::AutostartStateNotSet.text().to_string(),
            Self::Ok => K::AutostartStateOk.text().to_string(),
            Self::Disabled => K::AutostartStateDisabled.text().to_string(),
            Self::PathMismatch { expected, actual } => fill(
                K::AutostartStatePathMismatch.text(),
                &[("actual", actual), ("expected", expected)],
            ),
            Self::NoLogonTrigger => K::AutostartStateNoLogonTrigger.text().to_string(),
            // 不自带前缀套壳：各条原因本身就是完整句子，再加一层
            // 「状态未知（…）」会变成双层括号（审查 P3）
            Self::Unknown(reason) => reason.clone(),
        }
    }
}

/// 查询开机自启的真实状态（SYS-4 / issue #242）。
pub fn query() -> AutostartState {
    task::query()
}

/// 设置开机自启（SYS-4）：创建/删除登录时运行的任务计划。
///
/// **返回查询到的真实状态**，不是「schtasks 是否返回 0」——后者建出任务就算成功，
/// 被安全软件立刻禁用也照样报成功（issue #242 的核心）。
///
/// 执行级别跟随当前进程（ADR 0048）：已提权时 `/RL HIGHEST`，否则 `/RL LIMITED`。
/// 标准用户建不了 HIGHEST 任务（schtasks 直接拒绝），而降级任务本身也拿不到
/// 更高权限，所以普通权限下只有 LIMITED 有意义。
pub fn set_autostart(enabled: bool) -> AutostartState {
    // 当前 exe 路径异常（过长被截断等）时不要往任务里写坏路径：
    // 写进去会变成「路径失效」，用户重开自启也修不好。
    let path = exe_path();
    if enabled && path.is_empty() {
        return AutostartState::Unknown(crate::i18n::SettingsKey::AutostartStateNoExePath.text().to_string());
    }
    let ok = if enabled {
        let level = if crate::app::elevation::is_elevated() {
            "HIGHEST"
        } else {
            "LIMITED"
        };
        let quoted = exe_path_quoted();
        run_schtasks(&[
            "/Create", "/F", "/TN", TASK_NAME, "/TR", &quoted, "/SC", "ONLOGON", "/RL", level,
        ])
    } else {
        // 删不掉（任务本来就不存在）也算成功：目标状态已达成
        run_schtasks(&["/Delete", "/F", "/TN", TASK_NAME]) || matches!(query(), AutostartState::NotSet)
    };
    if !ok {
        // 不把 `AutostartFailed` 文本塞进 `Unknown`：那样会被套成
        // 「状态未知（开机自启设置失败：…）」两层括号，读起来像机器翻译。
        // `Unknown` 是「没拿到真实状态」，就是这一情形本身的描述。
        return AutostartState::Unknown(crate::i18n::SettingsKey::AutostartStateCommandFailed.text().to_string());
    }
    // **回读验证**：建/删完立刻查一次，把「报成功但实际没生效」的情况抓出来
    query()
}
