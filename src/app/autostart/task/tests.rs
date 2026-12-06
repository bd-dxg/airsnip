// SPDX-License-Identifier: GPL-3.0-only
//! 任务计划状态判定的单元测试（SYS-4 / issue #242）。
//!
//! 换 COM 之后，「读 XML 猜状态」那套测试整批删除：`TASK_STATE` 与触发器的读取
//! 属于系统 API，再喂一份手写的 XML 只会重复验证我们自己发明的前提。
//! 现在守的是 [`classify`] —— COM 给到的数据怎么映射成用户看到的那几种状态。
//! 真实端到端由 `cargo test -- --ignored autostart` 覆盖。

use super::*;
use windows::Win32::System::TaskScheduler::{
    TASK_STATE_QUEUED, TASK_STATE_READY, TASK_STATE_RUNNING, TASK_STATE_UNKNOWN,
};

/// 就绪 + 启用 + 路径一致 = 唯一会自启的状态。
#[test]
fn ready_with_matching_path_is_ok() {
    assert_eq!(
        classify(
            TASK_STATE_READY,
            true,
            r"C:\apps\airsnip.exe",
            true,
            r"C:\apps\airsnip.exe"
        ),
        AutostartState::Ok
    );
}

/// 被安全软件禁用（issue #242 的一种成因）：`Enabled=false` 就够，不看 `State`。
#[test]
fn disabled_task_reports_disabled() {
    // 即便命令与路径都正常，被禁用就不是「开」
    let s = classify(
        TASK_STATE_READY,
        false,
        r"C:\apps\airsnip.exe",
        true,
        r"C:\apps\airsnip.exe",
    );
    assert_eq!(s, AutostartState::Disabled);
    assert!(!s.shows_enabled());
    // 被禁用时也不该因为「命令读不出来」改口说 Unknown：禁用是更确定的信息
    assert_eq!(
        classify(TASK_STATE_DISABLED, false, "", false, r"C:\apps\airsnip.exe"),
        AutostartState::Disabled
    );
}

/// `State == DISABLED` 与 `Enabled == false` 任一条成立都判禁用：
/// 前者是运行态、后者是配置态，服务在两者上偶尔不同步（审查 P2）。
#[test]
fn either_state_or_enabled_marks_disabled() {
    assert_eq!(
        classify(TASK_STATE_DISABLED, true, r"C:\a.exe", true, r"C:\a.exe"),
        AutostartState::Disabled,
        "State 说禁用、Enabled 说启用时，按状态判禁用"
    );
    assert_eq!(
        classify(TASK_STATE_READY, false, r"C:\a.exe", true, r"C:\a.exe"),
        AutostartState::Disabled,
        "State 说就绪、Enabled 说禁用时，按配置判禁用"
    );
}

/// 程序挪过位置（另一种成因）：任务记的还是旧路径，登录时启动不了。
#[test]
fn stale_path_is_reported_as_path_mismatch() {
    match classify(
        TASK_STATE_READY,
        true,
        r"D:\old\airsnip.exe",
        true,
        r"D:\new\airsnip.exe",
    ) {
        AutostartState::PathMismatch { expected, actual } => {
            assert_eq!(actual, r"D:\old\airsnip.exe");
            assert_eq!(expected, r"D:\new\airsnip.exe");
        }
        other => panic!("应判为路径失效：{other:?}"),
    }
}

/// 路径比较不区分大小写，但不做「同名即可」的宽松匹配。
#[test]
fn path_compare_is_case_insensitive_but_exact() {
    assert_eq!(
        classify(
            TASK_STATE_READY,
            true,
            r"C:\Apps\AirSnip.EXE",
            true,
            r"C:\apps\airsnip.exe"
        ),
        AutostartState::Ok
    );
    // 同名不同目录必须算失效（否则从 zip 换目录解压会一直「看起来正常」）
    assert!(matches!(
        classify(
            TASK_STATE_READY,
            true,
            r"D:\other\airsnip.exe",
            true,
            r"C:\apps\airsnip.exe"
        ),
        AutostartState::PathMismatch { .. }
    ));
}

/// 没有「登录时」触发器：任务在、也启用，但开机不会跑。
#[test]
fn missing_logon_trigger_is_reported() {
    assert_eq!(
        classify(
            TASK_STATE_READY,
            true,
            r"C:\apps\airsnip.exe",
            false,
            r"C:\apps\airsnip.exe"
        ),
        AutostartState::NoLogonTrigger
    );
}

/// 拿不到启动命令（action 里没有 exec）不硬猜，报未知。
#[test]
fn empty_command_is_unknown() {
    assert!(matches!(
        classify(TASK_STATE_READY, true, "", true, r"C:\apps\airsnip.exe"),
        AutostartState::Unknown(_)
    ));
}

/// `QUEUED` / `RUNNING` / `READY` 都不是「被禁用」：它们只是运行态。
#[test]
fn running_states_are_not_disabled() {
    for state in [TASK_STATE_QUEUED, TASK_STATE_RUNNING, TASK_STATE_READY] {
        assert_eq!(
            classify(state, true, r"C:\apps\airsnip.exe", true, r"C:\apps\airsnip.exe"),
            AutostartState::Ok,
            "{state:?} 不应判成禁用"
        );
    }
}

/// **`TASK_STATE_UNKNOWN` 是「不知道」，不是「启用」**（审查 P2）。
///
/// 文档对它的定义就是 "The state of the task is unknown."。既然 `Enabled` 已经
/// 确认任务启用，剩下能确定的只有「它没有被禁用」，而「就绪 / 还没跑过」这层
/// 信息缺着 —— 这时报 `Ok` 就是在假装知道。
#[test]
fn unknown_state_is_not_reported_as_ok() {
    let s = classify(
        TASK_STATE_UNKNOWN,
        true,
        r"C:\apps\airsnip.exe",
        true,
        r"C:\apps\airsnip.exe",
    );
    assert!(matches!(s, AutostartState::Unknown(_)), "UNKNOWN 不应判 Ok：{s:?}");
    assert!(!s.shows_enabled(), "拿不到状态时开关不能显示为开");
    // 但 Enabled=false 时结论仍是确定的：禁用比「未知」更强
    assert_eq!(
        classify(
            TASK_STATE_UNKNOWN,
            false,
            r"C:\apps\airsnip.exe",
            true,
            r"C:\apps\airsnip.exe"
        ),
        AutostartState::Disabled
    );
}

/// `schtasks /TR "\"C:\x.exe\""` 存进去带一层引号，比对前要剥掉。
#[test]
fn quotes_are_stripped_from_command() {
    assert_eq!(unquote(r#""C:\apps\airsnip.exe""#), r"C:\apps\airsnip.exe");
    // 没有引号时原样返回（第三方工具重建过任务时可能不带）
    assert_eq!(unquote(r"C:\apps\airsnip.exe"), r"C:\apps\airsnip.exe");
}

/// 描述文本要能直接贴进反馈：三种异常各自可读。
#[test]
fn describe_is_readable() {
    assert!(AutostartState::NotSet.describe().contains("关"));
    assert!(AutostartState::Disabled.describe().contains("禁用"));
    assert!(
        AutostartState::PathMismatch {
            expected: "a".into(),
            actual: "b".into()
        }
        .describe()
        .contains("路径失效")
    );
}

/// `Unknown` 的描述就是原因本身，不能再套一层「状态未知（…）」：
/// 各条原因自带完整句子，套一层会变成双层括号（审查 P3）。
///
/// 这直接决定设置面板失败弹框的可读性——它把 `describe()` 填进
/// `AutostartNotApplied` 的 `{reason}` 占位符。
#[test]
fn unknown_describe_has_no_double_wrapping() {
    let reason = crate::i18n::SettingsKey::AutostartStateQueryFailed.text().to_string();
    let desc = AutostartState::Unknown(reason.clone()).describe();
    assert_eq!(desc, reason, "Unknown 应原样输出原因");
    assert!(!desc.contains("状态未知"), "不应再套一层前缀：{desc}");

    // 弹框模板也不应把原因包进括号里（否则与自带的括号叠成两层）
    let full = crate::i18n::fill(
        crate::i18n::SettingsKey::AutostartNotApplied.text(),
        &[("reason", &desc)],
    );
    assert!(!full.contains("（（"), "模板与原因不应叠出双层括号：{full}");
}

/// `exe_path` 必须是当前测试二进制自身的完整路径（未被截断）。
#[test]
fn exe_path_is_not_truncated() {
    let p = exe_path();
    assert!(!p.is_empty(), "不应返回空串");
    assert!(p.len() < 1024, "不应顶到缓冲区");
    assert!(std::path::Path::new(&p).is_file(), "应是真实存在的可执行文件：{p}");
}

/// 真机集成测试（需手动触发）：查本机的任务计划，把结果打出来。
///
/// `NotSet` 也正常——本机没建任务时就是它。
/// `cargo test -- --ignored --nocapture autostart_query_real_task`
#[test]
#[ignore = "需要真实的任务计划服务"]
fn autostart_query_real_task() {
    let state = query();
    println!("自启真实状态：{:?} / {}", state, state.describe());
    assert!(!matches!(state, AutostartState::Unknown(_)), "查询不该失败：{state:?}");
}

/// 真机集成测试（需手动触发）：**任务不存在**时必须落 `NotSet`，不是 `Unknown`。
///
/// 这条守的是「任务不存在」与「拿不到」的分流（`on_error` 的 HRESULT 判定）：
/// 把权限错误当 `NotSet` 会让开关显示成「关」，把 `NotSet` 当错误又会让
/// 没开自启的用户看到「状态未知」。名字取一个绝不会存在的。
#[test]
#[ignore = "需要真实的任务计划服务"]
fn missing_task_is_not_set_on_real_service() {
    let state = query_named("airsnip-该任务不存在-9f3c");
    assert_eq!(state, AutostartState::NotSet, "任务不存在应判 NotSet：{state:?}");
}

/// 真机集成测试（需手动触发）：`airsnip` 任务存在时必须能读出真实状态。
///
/// 本机没建任务时它会自动跳过（不算失败）。
/// `cargo test -- --ignored --nocapture existing_task_reads_real_state`
#[test]
#[ignore = "需要真实的任务计划服务"]
fn existing_task_reads_real_state() {
    let state = query();
    if state == AutostartState::NotSet {
        println!("本机没建 airsnip 任务，跳过");
        return;
    }
    println!("airsnip 任务真实状态：{:?} / {}", state, state.describe());
    assert!(
        matches!(
            state,
            AutostartState::Ok
                | AutostartState::Disabled
                | AutostartState::NoLogonTrigger
                | AutostartState::PathMismatch { .. }
        ),
        "任务存在时应读出具体状态，而不是 Unknown：{state:?}"
    );
}
