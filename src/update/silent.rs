// SPDX-License-Identifier: GPL-3.0-only
//! 后台静默更新（SYS-7 / ADR 0061，issue #282）：
//! 检查到新版本后在后台下载并校验 → 写暂存标记 → 用户退出时（或下次启动时兜底）
//! 交给替换脚本，绝不截图中途杀进程。
//!
//! 暂存包、暂存标记与失败记录都放在配置目录下的 `update\`（与配置同目录，
//! ADR 0067：便携模式即 exe 同目录；不可写回退 `%APPDATA%\airsnip\update\`；
//! 不用会被系统清理 / 跨用户共享的 `%TEMP%`）：
//! - `airsnip-update-<版本>.exe`：已校验的安装包；
//! - `pending-update.txt`：版本 + 已校验的 SHA-256；
//! - `update-failed.txt`：同版本失败后不再自动重复下载。
//!
//! 交给替换脚本前**重新校验一次** SHA-256（磁盘上的包可能被其它程序动过）。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use sha2::{Digest, Sha256};

use super::manifest::encode_hex;
use super::{Update, install};

/// 系统正在关机 / 注销：不启动替换脚本（脚本会被强行终止，白留临时文件）。
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);

/// 标记系统进入关机流程（`WM_QUERYENDSESSION` 时调用）。
pub fn mark_shutdown() {
    SHUTTING_DOWN.store(true, Ordering::Release);
}

/// 是否处于关机 / 注销流程。
pub fn shutting_down() -> bool {
    SHUTTING_DOWN.load(Ordering::Acquire)
}

/// 更新目录的纯计算部分（便于测试）：配置目录下的 `update`。
fn update_dir_in(config_dir: &std::path::Path) -> PathBuf {
    config_dir.join("update")
}

/// 更新目录：配置目录下的 `update`（与 `Config::config_dir` 同源，ADR 0067 后随配置目录走）。
///
/// 单测（`cfg(test)`）走临时目录、每个进程一个，避免往真实用户目录写测试垃圾。
pub fn update_dir() -> PathBuf {
    #[cfg(test)]
    {
        std::env::temp_dir().join(format!("airsnip-update-test-{}", std::process::id()))
    }
    #[cfg(not(test))]
    {
        update_dir_in(&crate::settings::Config::config_dir())
    }
}

/// 会话中是否正在交互（截图 / 标注覆盖层在跑、设置面板开着、贴图编辑中）：
/// 有交互时**绝不**启动替换脚本（ADR 0061：不在截图中途杀进程）。
pub fn interactive_blocked(overlay_running: bool, settings_open: bool, pin_editing: bool) -> bool {
    overlay_running || settings_open || pin_editing
}

fn pending_path() -> PathBuf {
    update_dir().join("pending-update.txt")
}

fn failed_path() -> PathBuf {
    update_dir().join("update-failed.txt")
}

/// 已暂存的更新：版本号 + 已校验的摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Staged {
    pub version: String,
    pub sha256: String,
}

/// 暂存安装包：写标记文件（两行：版本、摘要）。路径本身由版本号推导，
/// 与 `install::download_into` 在 `update_dir()` 下的命名保持一致。
pub fn write_staged(version: &str, sha256: &str) -> Result<(), String> {
    std::fs::create_dir_all(update_dir()).map_err(|e| format!("创建更新目录失败：{e}"))?;
    let body = format!("{version}\n{}\n", sha256.trim().to_ascii_lowercase());
    std::fs::write(pending_path(), body).map_err(|e| format!("写入暂存标记失败：{e}"))
}

/// 读取暂存标记（没有或格式非法返回 None）。
pub fn read_staged() -> Option<Staged> {
    let text = std::fs::read_to_string(pending_path()).ok()?;
    let mut lines = text.lines();
    let version = lines.next()?.trim().to_string();
    let sha256 = lines.next()?.trim().to_ascii_lowercase();
    let v = super::version::Version::parse(&version)?;
    if sha256.len() != 64 || version.is_empty() {
        return None;
    }
    Some(Staged {
        version: format!("{}.{}.{}", v.major, v.minor, v.patch),
        sha256,
    })
}

/// 清掉暂存标记（安装已交给替换脚本 / 暂存失效时调用）。
pub fn clear_staged() {
    let _ = std::fs::remove_file(pending_path());
}

/// 该版本是否已失败过（不再自动重复下载，避免每次启动都白下一遍）。
pub fn failed_for(version: &str) -> bool {
    std::fs::read_to_string(failed_path())
        .ok()
        .is_some_and(|s| s.trim() == version.trim())
}

/// 记录失败版本。
pub fn mark_failed(version: &str) {
    let _ = std::fs::create_dir_all(update_dir());
    let _ = std::fs::write(failed_path(), format!("{}\n", version.trim()));
}

/// 清除失败记录（有新版本或用户手动重试成功后）。
pub fn clear_failed() {
    let _ = std::fs::remove_file(failed_path());
}

/// 暂存包路径（与 `install::download_into` 的命名一致，在配置目录的 `update` 下）。
pub fn staged_exe_path(version: &str) -> Option<PathBuf> {
    let v = super::version::Version::parse(version)?;
    Some(update_dir().join(format!("airsnip-update-{}.{}.{}.exe", v.major, v.minor, v.patch)))
}

/// 计算文件 SHA-256（小写十六进制），失败返回 None。
pub fn file_sha256(path: &std::path::Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Some(encode_hex(&hasher.finalize()))
}

/// 校验暂存的安装包：标记存在、文件存在且摘要一致。
/// 校验失败会顺手清掉失效的标记与残包。
pub fn verify_staged() -> Option<(Staged, PathBuf)> {
    let staged = read_staged()?;
    let exe = staged_exe_path(&staged.version)?;
    let actual = file_sha256(&exe)?;
    if !actual.eq_ignore_ascii_case(&staged.sha256) {
        clear_staged();
        let _ = std::fs::remove_file(&exe);
        return None;
    }
    Some((staged, exe))
}

/// 静默下载并暂存：下载 → 校验和（`install::download_into` 内完成）→ 写暂存标记。
/// 失败写入失败记录，下次不再为该版本自动重试。
pub fn stage(u: &Update) -> Result<(), String> {
    let version = format!("{}.{}.{}", u.version.major, u.version.minor, u.version.patch);
    if failed_for(&version) {
        return Err(format!("版本 {version} 曾静默更新失败，跳过"));
    }
    // 下载期间让关于页看到进度（`Phase::Downloading` / `Installing`，ADR 0061）
    super::state::set(super::state::Phase::Downloading {
        version: version.clone(),
        percent: 0,
    });
    match install::download_into(&update_dir(), &u.version, &u.manifest.url, &u.manifest.sha256) {
        Ok(path) => {
            // 下完后落盘前再核一次（下载函数已校验过，这里防写入中断）
            let actual = file_sha256(&path).ok_or("暂存安装包读取失败")?;
            if !actual.eq_ignore_ascii_case(&u.manifest.sha256) {
                let _ = std::fs::remove_file(&path);
                mark_failed(&version);
                return Err("暂存安装包校验失败".into());
            }
            // 暂存完成：回到待定阶段（不是正在安装，等退出/下次启动才替换）
            write_staged(&version, &u.manifest.sha256)?;
            clear_failed();
            super::state::set(super::state::Phase::Available {
                version: version.clone(),
            });
            Ok(())
        }
        Err(e) => {
            mark_failed(&version);
            Err(e)
        }
    }
}

/// 若暂存校验通过：清标记（避免重复安装）→ 启动替换脚本。
/// 返回是否已启动替换（调用方据此决定退出进程）。
pub fn launch_if_ready() -> bool {
    if shutting_down() {
        return false;
    }
    launch_staged()
}

/// 纯逻辑部分：不看关机标志，只校验并启动暂存包（供测试不污染全局标志）。
///
/// 失败退避：同版本已尝试过安装（`failed_for`）则直接丢弃；`spawn_replacer` 失败
/// 记失败并删残包；`spawn_replacer` **成功之后**才清暂存标记，并记下已交接的版本——
/// 若脚本执行时 `copy` 失败、旧版重启，下次启动不会再为同一版本重新下载。
fn launch_staged() -> bool {
    let Some((staged, exe)) = verify_staged() else {
        return false;
    };
    if failed_for(&staged.version) {
        clear_staged();
        let _ = std::fs::remove_file(&exe);
        return false;
    }
    let Ok(target) = install::current_exe() else {
        // 拿不到当前 exe 路径：保留标记与包，下次启动再试
        return false;
    };
    if install::spawn_replacer(&exe, &target).is_err() {
        mark_failed(&staged.version);
        clear_staged();
        let _ = std::fs::remove_file(&exe);
        return false;
    }
    mark_failed(&staged.version);
    clear_staged();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// 暂存 / 失败标记都在固定文件路径上：测试并行执行会互相覆盖，串行化。
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn lock() -> std::sync::MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 暂存标记往返：写入后能读回规范化版本与摘要。
    #[test]
    fn staged_marker_roundtrip() {
        let _g = lock();
        let tag = std::process::id().to_string();
        let version = format!("99.9.{}", tag.parse::<u32>().unwrap_or(1) % 9000);
        let sha = "AB".repeat(32);
        write_staged(&version, &sha).expect("写标记");
        let got = read_staged().expect("读回标记");
        assert_eq!(got.version, version);
        assert_eq!(got.sha256, sha.to_ascii_lowercase(), "摘要应规范为小写");
        clear_staged();
        assert!(read_staged().is_none(), "清掉后不应再读到");
    }

    /// 非法暂存标记（版本号解析失败 / 摘要长度不对）当作没有。
    #[test]
    fn invalid_marker_is_ignored() {
        let _g = lock();
        let _ = std::fs::write(pending_path(), "not-a-version\naa\n");
        assert!(read_staged().is_none());
        let _ = std::fs::write(pending_path(), "1.2.3\nshort\n");
        assert!(read_staged().is_none());
        let _ = std::fs::remove_file(pending_path());
    }

    /// 失败记录按版本隔离；清掉后不再命中。
    #[test]
    fn failed_record_is_per_version() {
        let _g = lock();
        let v = format!("88.8.{}", std::process::id() % 9000);
        clear_failed();
        assert!(!failed_for(&v));
        mark_failed(&v);
        assert!(failed_for(&v));
        assert!(!failed_for("0.0.1-other"), "别的版本不受影响");
        clear_failed();
        assert!(!failed_for(&v));
    }

    /// 更新目录生产路径在配置目录下的 `update`（ADR 0067：便携模式即 exe 同目录），
    /// 不是 `%TEMP%`（用户反馈：临时目录不靠谱）；
    /// 单测里 `update_dir()` 走按进程隔离的临时目录，不碰真实用户目录。
    #[test]
    fn update_dir_lives_under_config_dir() {
        let d = update_dir_in(&crate::settings::Config::config_dir());
        assert!(d.ends_with("update"), "应为配置目录下的 update：{}", d.display());
        assert!(d.starts_with(crate::settings::Config::config_dir()));
        assert!(
            !d.starts_with(std::env::temp_dir()),
            "不应落在临时目录：{}",
            d.display()
        );
        let test_dir = update_dir();
        assert!(test_dir.starts_with(std::env::temp_dir()));
        assert!(staged_exe_path("1.2.3").unwrap().starts_with(&test_dir));
    }

    /// 交互中（截图 / 标注覆盖层、设置面板、贴图编辑）不得启动替换。
    #[test]
    fn interactive_states_block_launch() {
        assert!(!interactive_blocked(false, false, false));
        assert!(interactive_blocked(true, false, false), "截图/标注中不打断");
        assert!(interactive_blocked(false, true, false), "设置面板开着不打断");
        assert!(interactive_blocked(false, false, true), "贴图编辑中不打断");
    }

    /// 暂存路径由版本号推导；非法版本返回 None。
    #[test]
    fn staged_exe_path_follows_version() {
        let p = staged_exe_path("1.2.3").expect("应能解析");
        assert!(p.to_string_lossy().contains("airsnip-update-1.2.3.exe"));
        assert!(staged_exe_path("乱写").is_none());
    }

    /// 暂存包校验失败：返回 None，并清掉标记与残包。
    #[test]
    fn verify_staged_rejects_tampered_exe() {
        let _g = lock();
        let v = format!("77.7.{}", std::process::id() % 9000);
        let exe = staged_exe_path(&v).expect("路径");
        std::fs::write(&exe, b"not the real package").expect("写残包");
        write_staged(&v, &"0".repeat(64)).expect("写标记");
        assert!(verify_staged().is_none(), "摘要不符必须拒装");
        assert!(read_staged().is_none(), "失效标记应被清掉");
        assert!(!exe.exists(), "残包应被删掉");
    }

    /// 关机标记一旦设置，`launch_if_ready` 不应启动替换。
    /// 注意：这里会把全局关机标志置真，不调 `launch_staged`，避免受其它测试顺序影响。
    #[test]
    fn shutdown_blocks_launch() {
        mark_shutdown();
        assert!(shutting_down());
        assert!(!launch_if_ready(), "关机流程中不应启动替换脚本");
    }
}
