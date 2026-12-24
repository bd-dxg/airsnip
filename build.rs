// SPDX-License-Identifier: GPL-3.0-only
//! 构建脚本：嵌入 Windows manifest 与图标资源。
//! release 构建声明 highestAvailable（管理员账户自动提权、标准用户普通权限），
//! dev 构建不提权（见 ADR 0003 / 0048）。

fn main() {
    let profile = std::env::var("PROFILE").unwrap_or_default();
    let rc = if profile == "release" { "app.rc" } else { "app.dev.rc" };
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.dev.rc");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=app.dev.manifest");
    // 图标资源也要 watch：否则只换 app.ico 时 cargo 不会重跑 build.rs，图标不生效
    println!("cargo:rerun-if-changed=assets/icons/app.ico");
    // 测试包信息（ADR 0065）：这三个环境变量由 package.ps1 注入，变化时必须重编，
    // 否则 cargo 复用旧缓存，注入的打包日期 / 到期日不生效。
    println!("cargo:rerun-if-env-changed=AIRSNIP_TEST_TAG");
    println!("cargo:rerun-if-env-changed=AIRSNIP_TEST_BUILD_DATE");
    println!("cargo:rerun-if-env-changed=AIRSNIP_TEST_EXPIRE");
    let _ = embed_resource::compile(rc, embed_resource::NONE);
}
