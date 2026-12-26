// SPDX-License-Identifier: GPL-3.0-only
//! 配置目录判定（SYS-5 / ADR 0067）：优先程序所在目录（便携），不可写时回退
//! `%APPDATA%\airsnip`。启动时做一次写探测，读写同源、进程内只判定一次。
//!
//! 便携模式下若便携目录还没有 `config.toml` 而旧位置有，`Config::load` 会先原样复制
//! 一份过去（保留旧文件），`migrated()` 供启动气泡提示与设置页显示。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// 配置目录来源。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    /// exe 同目录（可写）。
    Portable,
    /// 回退到 `%APPDATA%\airsnip`。
    Fallback,
}

struct Resolved {
    dir: PathBuf,
    source: Source,
}

static RESOLVED: OnceLock<Resolved> = OnceLock::new();
/// 本次运行是否把旧配置复制到了便携目录（启动气泡提示用）。
static MIGRATED: AtomicBool = AtomicBool::new(false);

/// 配置目录（进程内只判定一次）。
pub fn dir() -> PathBuf {
    resolved().dir.clone()
}

/// 配置目录来源（设置页 / 启动提示据此判断是否回退）。
pub fn source() -> Source {
    resolved().source
}

/// 本次启动是否刚从 `%APPDATA%` 复制了旧配置。
pub fn migrated() -> bool {
    MIGRATED.load(Ordering::Relaxed)
}

fn resolved() -> &'static Resolved {
    RESOLVED.get_or_init(|| resolve(exe_dir().as_deref(), &appdata_dir(), probe_writable))
}

/// exe 所在目录。
fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// 旧配置目录：`%APPDATA%\airsnip`。
pub(super) fn appdata_dir() -> PathBuf {
    let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(appdata).join("airsnip")
}

/// 判定逻辑（纯计算 + 注入探测，便于单测）：exe 目录可写走便携，否则回退 AppData。
fn resolve(exe_dir: Option<&Path>, appdata: &Path, probe: impl Fn(&Path) -> bool) -> Resolved {
    match exe_dir {
        Some(dir) if probe(dir) => Resolved {
            dir: dir.to_path_buf(),
            source: Source::Portable,
        },
        _ => Resolved {
            dir: appdata.to_path_buf(),
            source: Source::Fallback,
        },
    }
}

/// 目录写探测：在目标目录建一个临时文件再删掉（文件名带进程号，避免与别的实例撞名）。
fn probe_writable(dir: &Path) -> bool {
    // 单测不往真实编译目录写探测文件（判定逻辑由 `resolve` 的纯函数测试覆盖）
    #[cfg(test)]
    {
        let _ = dir;
        false
    }
    #[cfg(not(test))]
    {
        let probe = dir.join(format!(".airsnip-probe-{}", std::process::id()));
        let ok = std::fs::write(&probe, b"").is_ok();
        let _ = std::fs::remove_file(&probe);
        ok
    }
}

/// 首次启动迁移（ADR 0067）：便携目录没有 `config.toml`、旧位置有时原样复制过去
/// （保留旧文件；旧文件损坏也照搬，由 `Config::load` 的容错兜底）。
/// 返回是否发生了复制。
pub fn migrate_legacy(portable_config: &Path, old_config: &Path) -> bool {
    if portable_config.exists() || !old_config.is_file() {
        return false;
    }
    let Some(parent) = portable_config.parent() else {
        return false;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    if std::fs::copy(old_config, portable_config).is_err() {
        return false;
    }
    MIGRATED.store(true, Ordering::Relaxed);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("airsnip-loc-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// 判定：exe 目录可写走便携；不可写或取不到 exe 目录都回退 AppData。
    #[test]
    fn resolve_prefers_portable_and_falls_back() {
        let appdata = PathBuf::from(r"C:\AppData\airsnip");
        let exe = PathBuf::from(r"D:\Tools\AirSnip");
        let r = resolve(Some(&exe), &appdata, |_| true);
        assert_eq!(r.source, Source::Portable);
        assert_eq!(r.dir, exe);

        let r = resolve(Some(&exe), &appdata, |_| false);
        assert_eq!(r.source, Source::Fallback);
        assert_eq!(r.dir, appdata);

        let r = resolve(None, &appdata, |_| true);
        assert_eq!(r.source, Source::Fallback);
    }

    /// 迁移：便携目录没有 config 时原样复制（保留旧文件）；已有便携配置不覆盖；旧文件缺失不复制。
    #[test]
    fn migrate_legacy_copies_once_and_keeps_old() {
        let root = temp_dir("migrate");
        let portable = root.join("portable").join("config.toml");
        let old = root.join("old").join("config.toml");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "language = \"zh-CN\"\n").unwrap();

        assert!(migrate_legacy(&portable, &old), "旧配置存在时应复制");
        assert_eq!(std::fs::read_to_string(&portable).unwrap(), "language = \"zh-CN\"\n");
        assert!(old.is_file(), "旧文件应保留");

        // 已有便携配置：不覆盖
        std::fs::write(&portable, "theme = \"dark\"\n").unwrap();
        assert!(!migrate_legacy(&portable, &old));
        assert_eq!(std::fs::read_to_string(&portable).unwrap(), "theme = \"dark\"\n");

        // 旧配置不存在：不复制
        let _ = std::fs::remove_file(&old);
        let fresh = root.join("fresh").join("config.toml");
        assert!(!migrate_legacy(&fresh, &old));
        assert!(!fresh.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    /// 损坏的旧配置也照搬（容错交给 Config::load），不在这里替用户判断好坏。
    #[test]
    fn migrate_legacy_copies_corrupt_file_as_is() {
        let root = temp_dir("corrupt");
        let portable = root.join("portable").join("config.toml");
        let old = root.join("old").join("config.toml");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "this is not toml [[[").unwrap();
        assert!(migrate_legacy(&portable, &old));
        assert_eq!(std::fs::read_to_string(&portable).unwrap(), "this is not toml [[[");
        let _ = std::fs::remove_dir_all(&root);
    }
}
