# 61. 后台静默更新：三档设置 + 退出/下次启动时替换

- 状态：已采纳（待用户验证）
- 影响范围：`src/settings/{mod,types,load}.rs`（`UpdateMode` 与迁移）、
  `src/update/silent.rs`（新）、`src/update/{check,mod}.rs`、`src/app/{mod,actions,tray,wndproc}.rs`、
  `src/settings/panel/{controls/sections,interact/rows,savepage/{mod,select},widgets,update,render_tests}.rs`
- 相关：SYS-7（自动更新）、issue #282、ADR 0018（更新链路与验签）、ADR 0047（i18n）

## 背景

issue #282：软件常驻托盘，用户很少主动打开「设置 → 关于」点更新；开启「启动时自动检查」后
仍要手动点下载安装。希望提供**可选的**后台静默更新。默认档（用户确认）为后台静默更新，
保留关闭 / 仅提示供用户改。

现状：`startup` 一次性定时器检查清单 → 验签 → 比对版本 → 弹托盘气泡；只有用户在关于页
点「更新到 vX」才会 `download_and_install` 并退出进程。

## 决策

### 1. 三档设置替换布尔开关（关于页一行下拉）

根级 `update_mode = "off" | "notify" | "silent"`：

- `silent`（默认，用户确认）：启动后检查，发现新版本在后台下载并校验，退出或下次启动时静默替换；
- `notify`：启动后检查，发现新版本弹托盘气泡（引入本功能前的行为；旧配置 `auto_check_update = true` 折算到这里）；
- `off`：不自动检查，只能手动检查。

关于页原来 `RowId::AutoCheckUpdate` 的开关行改成 `RowKind::Select` 下拉，**不新增行**
（关于页已无竖向余量）。旧配置只有 `auto_check_update = bool`：`Config::parse_with_migrations`
在缺 `update_mode` 时折算（`true → notify`、`false → off`）；新写盘不再输出旧字段。
`update_mode` 用 `Option<String>` 容错反序列化，未知值回落默认 `silent`（与 ADR 0047 同教训：
不能让一个字段把整份 `Config` 打成默认值）。

### 2. 静默模式流程：只在退出 / 下次启动替换

- 静默检查到新版本（`check_in_background(…, silent = true)`）后**不弹气泡**，
  在同一个后台线程里调 `silent::stage`：走既有 `install::download_into`（镜像顺序、边下边算
  SHA-256），落盘前再复核一次摘要，成功后写 `%APPDATA%\airsnip\update\pending-update.txt`
  （版本 + 摘要）。**暂存包、暂存标记、失败记录都放 `%APPDATA%\airsnip\update\`，不用 `%TEMP%`**
  （临时目录会被系统清理、跨用户共享，不可靠；`%APPDATA%` 路径由 `silent::update_dir` 统一给出，
  与 `Config::config_dir` 同源）。
- 替换只发生在**用户主动退出**（托盘「退出」，且**当前无交互**：截图 / 标注覆盖层不在跑、设置面板没开着、
  贴图没在编辑——`silent::interactive_blocked`）或**下次启动**时（`silent::launch_if_ready`）：
  复核摘要 → 清标记 → `install::spawn_replacer`。启动时的兜底是必要的：开机自启常驻、
  从不点「退出」的用户否则永远装不上。
- **绝不在截图 / 标注 / 贴图进行中杀进程**：静默模式不在会话中途退出；交互中跳过后暂存标记保留，下次再试。
- 暂存包交给替换脚本前**重新校验 SHA-256**（磁盘上的包可能被其它程序动过），不符则清标记与残包；
  核对失败不再重复用同一残包。
- 同版本静默下载失败 / 安装失败记 `%APPDATA%\airsnip\update\update-failed.txt`，
  该版本不再自动重试，避免每版白下 2 MB；版本变了自动重新尝试。
- `launch_staged` 在 `spawn_replacer` **成功之后**才清暂存标记，并记下已交接的版本（`failed_for`）：
  脚本启动本身失败时保留标记下次再试；脚本执行失败（安装目录不可写）后旧版重启，下次启动不会再为同版本重下。
- `WM_QUERYENDSESSION` 置全局关机标志，关机 / 注销路径不启动替换脚本。
- 关于页手动点「更新到 vX」时若静默模式已暂存同版本且校验通过，直接交接替换脚本
  （不重复下载）。

### 3. 与「关于页显示进度」的关系

静默下载期间 `state` 仍走 `Phase::Downloading` 等既有阶段，面板开着能看到；失败写
`Phase::Failed("静默更新失败")`，不弹窗。`src/update/` 的错误串按 ADR 0047 属 `$EXEMPT`。

## 已知边界

- 端到端替换未在本机真发版验证（需构造签名清单）；单测覆盖配置迁移、暂存标记校验、
  篡改拒绝、失败退避、关机阻断。
- `install::spawn_replacer` 在安装目录不可写时（非管理员放在 Program Files）仍会失败：
  旧程序重启，版本记失败，不再循环下载；用户可在关于页手动点重试。
- 用户从不退出也从不重启（长期不关机）时不会自动替换——这是刻意的保守取舍。
