// SPDX-License-Identifier: GPL-3.0-only
//! 任务计划解析与状态查询的单元测试（SYS-4 / issue #242）。
//! 从 `task` 拆出：生产代码只有 175 行，测试占 160 行会把单文件顶过 300 行硬上限。

use super::*;

/// 构造任务 XML：**顶层顺序与真实任务文件一致**。
///
/// 真实布局（实测 `C:\Windows\System32\Tasks\airsnip`）是
/// `RegistrationInfo → Triggers → Principals → Settings → Actions`，
/// 也就是 `<LogonTrigger>/<Enabled>` 排在 `<Settings>/<Enabled>` **之前**。
/// 早期版本把这个顺序写反了，于是测试把错误假设固定下来了（审查 P1）。
fn xml(enabled: bool, command: &str, logon: bool) -> String {
    let triggers = if logon {
        "<Triggers><LogonTrigger><Enabled>true</Enabled></LogonTrigger></Triggers>"
    } else {
        "<Triggers />"
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2">
  <RegistrationInfo><URI>\airsnip</URI></RegistrationInfo>
  {triggers}
  <Principals><Principal id="Author"><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings><Enabled>{enabled}</Enabled></Settings>
  <Actions><Exec><Command>{command}</Command></Exec></Actions>
</Task>"#
    )
}

/// 就绪 + 路径一致 = 唯一会自启的状态。
#[test]
fn ready_with_matching_path_is_ok() {
    let x = xml(true, r#""C:\apps\airsnip.exe""#, true);
    assert_eq!(parse_task_xml(&x, r"C:\apps\airsnip.exe"), AutostartState::Ok);
}

/// 被安全软件禁用：任务在、路径对，但 Enabled=false（issue #242 的一种成因）。
#[test]
fn disabled_task_is_reported() {
    let x = xml(false, r#""C:\apps\airsnip.exe""#, true);
    assert_eq!(parse_task_xml(&x, r"C:\apps\airsnip.exe"), AutostartState::Disabled);
    assert!(!parse_task_xml(&x, r"C:\apps\airsnip.exe").shows_enabled());
}

/// 程序挪过位置：任务记的还是旧路径，登录时启动不了（issue #242 的另一种成因）。
#[test]
fn moved_exe_is_reported_as_path_mismatch() {
    let x = xml(true, r#""D:\old\airsnip.exe""#, true);
    match parse_task_xml(&x, r"D:\new\airsnip.exe") {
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
    let x = xml(true, r#""C:\Apps\AirSnip.EXE""#, true);
    assert_eq!(parse_task_xml(&x, r"C:\apps\airsnip.exe"), AutostartState::Ok);
    // 同名不同目录必须算失效（否则从 zip 换目录解压会一直「看起来正常」）
    let y = xml(true, r#""D:\other\airsnip.exe""#, true);
    assert!(matches!(
        parse_task_xml(&y, r"C:\apps\airsnip.exe"),
        AutostartState::PathMismatch { .. }
    ));
}

/// 没有「登录时」触发器：任务有、也启用，但开机不会跑。
#[test]
fn missing_logon_trigger_is_reported() {
    let x = xml(true, r#""C:\apps\airsnip.exe""#, false);
    assert_eq!(
        parse_task_xml(&x, r"C:\apps\airsnip.exe"),
        AutostartState::NoLogonTrigger
    );
}

/// `<Enabled>` 缺省按启用处理（任务计划默认启用，被禁用才写 false）。
#[test]
fn missing_enabled_tag_means_enabled() {
    let x = r#"<Task><Actions><Exec><Command>"C:\apps\airsnip.exe"</Command></Exec></Actions>
<Triggers><LogonTrigger /></Triggers></Task>"#;
    assert_eq!(parse_task_xml(x, r"C:\apps\airsnip.exe"), AutostartState::Ok);
}

/// 结构不认识（没有 Command，或 Command 为空）不硬猜，报未知。
#[test]
fn missing_command_is_unknown() {
    // <Command></Command>：标签在、内容为空
    let x = xml(true, "", true);
    assert!(
        matches!(parse_task_xml(&x, r"C:\apps\airsnip.exe"), AutostartState::Unknown(_)),
        "空 Command 应判未知：{:?}",
        parse_task_xml(&x, r"C:\apps\airsnip.exe")
    );
    // 连 <Command> 标签都没有
    let y = "<Task><Actions /></Task>";
    assert!(matches!(
        parse_task_xml(y, r"C:\apps\airsnip.exe"),
        AutostartState::Unknown(_)
    ));
}

/// `<Enabled>` 在两个地方出现，且**触发器那一份排在前面**：必须取 `<Settings>` 里的。
///
/// 安全软件禁用启动项与 `schtasks /Change /DISABLE` 改的都是 `<Settings>/<Enabled>`，
/// 而 `<LogonTrigger>/<Enabled>` 可以仍是 true。取第一个就会把「任务被禁用」
/// 误判成启用（审查 P1）——这正是 issue #242 要区分的第一种成因。
#[test]
fn settings_enabled_wins_over_trigger_enabled() {
    // 真实顺序：Triggers 在前、Settings 在后；任务被禁用但触发器仍启用
    let x = r#"<Task>
  <Triggers><LogonTrigger><Enabled>true</Enabled></LogonTrigger></Triggers>
  <Settings><Enabled>false</Enabled></Settings>
  <Actions><Exec><Command>"C:\apps\airsnip.exe"</Command></Exec></Actions>
</Task>"#;
    assert_eq!(
        parse_task_xml(x, r"C:\apps\airsnip.exe"),
        AutostartState::Disabled,
        "任务被禁用时必须判 Disabled，不能被触发器的 true 盖掉"
    );

    // 反过来：任务启用但触发器被禁用 → 仍是 Ok（我们只关心任务级开关）
    let y = r#"<Task>
  <Triggers><LogonTrigger><Enabled>false</Enabled></LogonTrigger></Triggers>
  <Settings><Enabled>true</Enabled></Settings>
  <Actions><Exec><Command>"C:\apps\airsnip.exe"</Command></Exec></Actions>
</Task>"#;
    assert_eq!(parse_task_xml(y, r"C:\apps\airsnip.exe"), AutostartState::Ok);
}

/// 真实任务文件里 `<Settings>` 段很长（IdleSettings 等），`<Enabled>` 不在开头：
/// 必须真的框出区间再找，不能靠「文档里第一个」「Settings 后第一个」之类的偷懒。
#[test]
fn settings_enabled_found_deep_inside_section() {
    let x = r#"<Task>
  <Triggers><LogonTrigger><Enabled>true</Enabled></LogonTrigger></Triggers>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd></IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>false</Enabled>
    <Hidden>false</Hidden>
  </Settings>
  <Actions><Exec><Command>"C:\apps\airsnip.exe"</Command></Exec></Actions>
</Task>"#;
    assert_eq!(parse_task_xml(x, r"C:\apps\airsnip.exe"), AutostartState::Disabled);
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
    let reason = crate::i18n::SettingsKey::AutostartStateUnreadable.text().to_string();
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

/// 任务文件路径必须是 `%SystemRoot%\System32\Tasks\airsnip`。
#[test]
fn task_file_path_matches_expected_layout() {
    let p = task_file_path();
    assert!(
        p.ends_with(std::path::Path::new("System32").join("Tasks").join("airsnip")),
        "{p:?}"
    );
}

/// `exe_path` 必须是当前测试二进制自身的完整路径（未被截断）。
#[test]
fn exe_path_is_not_truncated() {
    let p = exe_path();
    assert!(!p.is_empty(), "不应返回空串");
    assert!(p.len() < 1024, "不应顶到缓冲区");
    assert!(std::path::Path::new(&p).is_file(), "应是真实存在的可执行文件：{p}");
}

/// 任务文件是带 BOM 的 UTF-16LE（实测 `FF FE` 开头）：按 UTF-8 读会直接失败。
#[test]
fn task_file_is_utf16le_with_bom() {
    let text = "<Task><Actions><Exec><Command>\"C:\\a.exe\"</Command></Exec></Actions></Task>";
    let mut bytes = vec![0xFF, 0xFE];
    for u in text.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    let decoded = decode_task_xml(&bytes).expect("应能解出 UTF-16LE");
    assert_eq!(decoded, text);
    // 纯 UTF-8（无 BOM）也能解
    assert_eq!(decode_task_xml(text.as_bytes()).as_deref(), Some(text));
}
