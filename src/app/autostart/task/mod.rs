// SPDX-License-Identifier: GPL-3.0-only
//! 任务计划 XML 解析与 `schtasks` 调用（SYS-4）：从父模块拆出，
//! 父模块只留状态枚举与对外入口。
//!
//! **任务是否存在按磁盘文件判断**，不靠 `schtasks` 退出码：退出码非 0 时既可能是
//! 「任务不存在」，也可能是「权限不足 / 服务不可用」，而错误串在中文系统上是
//! 本地化的（实测 `chcp 936` 下输出 `错误: 系统找不到指定的文件。`），按英文关键字
//! 匹配会在别的语言上全部落空。任务计划的真实存储是
//! `%SystemRoot%\System32\Tasks\<任务名>`——文件在就是有任务（约 1ms，普通权限可读），
//! 不在就是没任务，**不存在第三种解释**。

use super::AutostartState;

use windows::Win32::System::LibraryLoader::GetModuleFileNameW;

/// 任务计划名称：既是 `schtasks /TN` 的参数，也是磁盘上的文件名
/// （`%SystemRoot%\System32\Tasks\<TASK_NAME>`）。
///
/// **只能定义一份**：两处字面量不同步会导致「建的任务和查的任务不是同一个」。
pub(super) const TASK_NAME: &str = "airsnip";

/// 任务计划在磁盘上的路径（`%SystemRoot%\System32\Tasks\airsnip`）。
///
/// 这是任务计划服务的实现细节，但它比任何命令行解析都可靠：
/// - `schtasks /Query` 失败时无法区分「没任务」与「没权限」；
/// - 错误串随系统语言变，跨语言匹配必错。
fn task_file_path() -> std::path::PathBuf {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    std::path::Path::new(&root)
        .join("System32")
        .join("Tasks")
        .join(TASK_NAME)
}

/// 查询开机自启的真实状态（SYS-4 / issue #242）。
pub(super) fn query() -> AutostartState {
    let path = task_file_path();
    // 一步到位：`exists()` 预检 + `read` 之间是 TOCTOU（中间被删会落进
    // 「读不出来」的 Unknown），直接按 `read` 的错误类型分流
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        // 文件不存在 = 没开自启（最常见的情况）
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return AutostartState::NotSet,
        // 文件在但读不出来（权限不足 / 被安全软件锁住）：不假装知道
        Err(_) => {
            return AutostartState::Unknown(crate::i18n::SettingsKey::AutostartStateUnreadable.text().to_string());
        }
    };
    match decode_task_xml(&bytes) {
        Some(xml) => parse_task_xml(&xml, &exe_path()),
        None => AutostartState::Unknown(crate::i18n::SettingsKey::AutostartStateUnreadable.text().to_string()),
    }
}

/// 解码任务计划文件：实测是**带 BOM 的 UTF-16LE**（`FF FE` 开头），
/// 与 `schtasks /XML` 输出到控制台的 ANSI 编码不一样。
///
/// 不采信 XML 声明里的 `encoding="UTF-16"`——那是任务服务自己写的，
/// 按 BOM 判断才是唯一可靠的（没有 BOM 时按 UTF-8 试）。
fn decode_task_xml(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return Some(String::from_utf16_lossy(&units));
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return Some(String::from_utf16_lossy(&units));
    }
    // 无 BOM：任务计划偶尔写 UTF-8（例如被第三方工具重建过）
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}

/// 从任务 XML 解析状态（纯函数，便于单测）。
///
/// `expected_exe` 是当前 exe 的完整路径（不带引号）。XML 里 `<Command>` 带的引号
/// 与首尾空白一并去掉再比。
pub(super) fn parse_task_xml(xml: &str, expected_exe: &str) -> AutostartState {
    let command = tag_text(xml, "Command").map(|c| unquote(c.trim()));
    let has_logon = xml.contains("<LogonTrigger>") || xml.contains("<LogonTrigger ");
    let enabled = task_enabled(xml);

    let Some(actual) = command.filter(|c| !c.is_empty()) else {
        // 有任务文件但没有可用的 <Command>：结构不认识，别硬猜
        return AutostartState::Unknown(crate::i18n::SettingsKey::AutostartStateNoCommand.text().to_string());
    };
    if !enabled {
        return AutostartState::Disabled;
    }
    if !has_logon {
        return AutostartState::NoLogonTrigger;
    }
    // 路径比较不区分大小写（Windows 路径），但要完整相等——
    // 只比文件名会漏掉「同名 exe 在不同目录」的经典情形。
    if actual.eq_ignore_ascii_case(expected_exe) {
        AutostartState::Ok
    } else {
        AutostartState::PathMismatch {
            expected: expected_exe.to_string(),
            actual,
        }
    }
}

/// 整个任务是否启用（`<Settings>/<Enabled>`）。
///
/// **不能直接取第一个 `<Enabled>`**：实测真实任务文件的顶层顺序是
/// `RegistrationInfo → Triggers → Principals → Settings → Actions`，所以
/// `<LogonTrigger>/<Enabled>`（触发器是否启用）**排在** `<Settings>/<Enabled>`
/// （整个任务是否启用）之前。取第一个会把「任务被禁用、触发器仍启用」误判为启用。
///
/// 而安全软件禁用启动项与 `schtasks /Change /DISABLE` 改的正是 `<Settings>` 那一份。
fn task_enabled(xml: &str) -> bool {
    // 先框出 `<Settings>...</Settings>` 区间，只在里面找
    let Some(settings) = tag_text(xml, "Settings") else {
        // 没有任何 Settings 段：不是我们能识别的结构，交给调用方后续判 Unknown
        return true;
    };
    // `<Settings>` 自己的 `<Enabled>` 缺省为 true（任务计划默认启用）
    tag_text(settings, "Enabled").is_none_or(|v| !v.trim().eq_ignore_ascii_case("false"))
}

/// 取第一个 `<tag>...</tag>` 的文本（含内部全部内容）。
///
/// 只适用于任务计划服务写出的扁平结构（实测标签不带命名空间前缀）；
/// 换成 COM API 的输出（带 `p:` 前缀）需要另写解析器。
fn tag_text<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(&xml[start..end])
}

/// 去掉一层首尾引号（`<Command>"C:\x.exe"</Command>`）。
fn unquote(s: &str) -> String {
    s.strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(s)
        .to_string()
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
