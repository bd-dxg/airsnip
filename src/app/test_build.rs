// SPDX-License-Identifier: GPL-3.0-only
//! 测试包（GitHub 预发布）的打包信息与到期判定（ADR 0065）。
//!
//! 打包时由 `scripts/package.ps1` 注入三个环境变量，这里用 `option_env!` 编译期读进常量：
//! 正式包三者都不存在，全部退化成分支外零开销。到期日当天仍可用，次日起启动弹窗退出；
//! 任何情况下不删文件、不清配置。

/// 测试包标识（如 `issue313`），正式包为 `None`。
pub fn tag() -> Option<&'static str> {
    non_empty(option_env!("AIRSNIP_TEST_TAG"))
}

/// 打包日期 `YYYY-MM-DD`。
pub fn build_date() -> Option<&'static str> {
    non_empty(option_env!("AIRSNIP_TEST_BUILD_DATE"))
}

/// 到期日 `YYYY-MM-DD`（打包日 + 10 天）。
pub fn expire() -> Option<&'static str> {
    non_empty(option_env!("AIRSNIP_TEST_EXPIRE"))
}

/// 是否测试包。
pub fn is_test() -> bool {
    tag().is_some()
}

/// 到期日已过：`today > expire` 才算过期（到期日当天仍可用）。
///
/// 任一日期不是合法 `YYYY-MM-DD` 一律按「不过期」处理：宁可放过，也不把正式包或
/// 被人改过资源的包变成砖头。不处理系统时钟回拨（时钟早于打包日期只会判成不过期）。
pub fn is_expired(today: &str, expire: &str) -> bool {
    valid_date(today) && valid_date(expire) && today > expire
}

/// 当前是否已过期：只有测试包且到期日合法且今天已过到期日才返回 true。
pub fn expired_now() -> bool {
    match expire() {
        Some(exp) => is_expired(&today(), exp),
        None => false,
    }
}

/// 今天的本地日期 `YYYY-MM-DD`（与 `settings::watermark::local_stamp` 同为 `GetLocalTime`）。
pub fn today() -> String {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02}", st.wYear, st.wMonth, st.wDay)
}

/// 软件标题（托盘提示 / 窗口标题 / 消息框标题）：测试包在标题后注明「测试版」（ADR 0065）。
pub fn app_title(base: &str) -> String {
    if is_test() {
        format!("{base}{}", crate::i18n::AppKey::TestTitleSuffix.text())
    } else {
        base.to_string()
    }
}

fn non_empty(v: Option<&'static str>) -> Option<&'static str> {
    v.filter(|s| !s.is_empty())
}

/// 只认 `YYYY-MM-DD`（10 个字符、第 5/8 位是 `-`、其余是 ASCII 数字）。
fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 到期日当天仍可用，次日才过期。
    #[test]
    fn boundary_day() {
        assert!(!is_expired("2026-01-01", "2026-01-02"));
        assert!(!is_expired("2026-01-02", "2026-01-02"));
        assert!(is_expired("2026-01-03", "2026-01-02"));
    }

    /// 跨月 / 跨年按字典序同样正确。
    #[test]
    fn cross_month_and_year() {
        assert!(!is_expired("2026-12-31", "2027-01-01"));
        assert!(is_expired("2027-01-02", "2027-01-01"));
    }

    /// 非法或空日期按不过期处理（宁可放过不误杀）。
    #[test]
    fn invalid_dates_never_expire() {
        assert!(!is_expired("", "2026-01-02"));
        assert!(!is_expired("2026-01-03", ""));
        assert!(!is_expired("2026/01/03", "2026-01-02"));
        assert!(!is_expired("2026-1-03", "2026-01-02"));
        assert!(!is_expired("2026-01-03", "not-a-date"));
        assert!(!is_expired("2026-01-03", "2026-01-02 "));
    }

    /// 测试包判定与 tag 一致；正式包（无 env）时三项全空。
    #[test]
    fn test_build_flags_follow_env() {
        assert_eq!(is_test(), tag().is_some());
        if !is_test() {
            assert_eq!(build_date(), None);
            assert_eq!(expire(), None);
            assert!(!expired_now());
        }
    }

    /// 测试包的软件标题要带「测试版」后缀，正式包标题不动。
    #[test]
    fn app_title_marks_test_build() {
        let base = "AirSnip 轻截";
        if is_test() {
            assert_ne!(app_title(base), base);
            assert!(app_title(base).starts_with(base));
        } else {
            assert_eq!(app_title(base), base);
        }
    }
}
