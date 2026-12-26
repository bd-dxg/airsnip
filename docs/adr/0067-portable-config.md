# ADR 0067：配置便携化（issue #323）

## 状态

已采纳。

## 背景

AirSnip 是解压即用的绿色单文件，但配置一直写在 `%APPDATA%\airsnip\config.toml`
（SYS-5），自动更新暂存也在同一目录。用户想整体复制一套配好的程序到另一台机器、
U 盘或移动目录时，配置留在原用户的 AppData 里要手动找；删掉程序后 AppData 里的
残留也不会一起带走。issue #323 反馈希望完全便携化，把配置放进程序所在目录。

## 决策

### 1. 始终跟随 exe 所在目录

- 配置固定写进 exe 同目录的 `config.toml`，自动更新暂存写进同目录 `update\`；
  不设开关、不需要标记文件（判定逻辑在 `src/settings/location.rs`）。
- 程序每次启动时对 exe 目录做一次写探测（建临时文件再删）：可写走便携，不可写
  （解压在 Program Files、只读盘）回退 `%APPDATA%\airsnip`；读写同源，进程内只判定一次。
- 长截图日志保持 `%TEMP%\airsnip\`（ADR 0046），不挪进程序目录，避免弄脏目录且日志本身可删。
- 旧位置 `%APPDATA%\airsnip\update\` 里已下载的暂存包不迁移，视为无暂存，下次重新检查更新。
- 测试包与正式版按所在目录自然使用各自的配置；ADR 0065 里「共用配置目录」的表述随之更新。

### 2. 老用户配置首次启动复制迁移

便携模式下 `Config::load`：便携目录没有 `config.toml` 且 `%APPDATA%\airsnip\config.toml`
存在时，原样复制过去。旧文件保留（回退旧版不丢设置）；旧文件损坏也照搬，交给
ADR 0047 的容错兜底，不替用户判断好坏；已有便携配置不覆盖。

### 3. 启动提示合并成一条托盘气泡

以下三件提示最多合并成一条气泡、每次运行只弹一次（`src/app/tray.rs`）：

1. 回退到 AppData：exe 目录不可写；
2. 配置已迁移：本次启动刚复制了旧配置；
3. 自启指向旧路径：`autostart::query()` 返回 `PathMismatch`（自启任务计划仍绑旧 exe 绝对路径）。
   只提示用户去设置页重开自启，不静默改系统任务。

### 4. 设置页显示当前配置路径

「通用」页末尾新增一行只读文本（`RowId::ConfigPath`，撑到内容区右缘、尾部截断），
显示 `Config::config_path()` 的真实路径（便携目录或回退的 AppData）；纯展示不可点。
该行使「通用」页行数变为 11 行，内容高 546 仍在固定窗口高 552 内。

## 影响

- `src/settings/location.rs`（新增）：目录判定、写探测、旧配置复制迁移、来源与迁移状态查询。
- `src/settings/load.rs`：`config_dir` 走 `location::dir()`，`load` 先做旧配置复制迁移。
- `src/update/silent.rs`：`update_dir` 继续与 `Config::config_dir` 同源，注释更新。
- `src/app/tray.rs`：新增启动提示合并气泡。
- `src/settings/panel/{controls.rs,controls/sections.rs,widgets.rs,savepage/mod.rs}`：
  通用页「配置文件位置」只读行。
- `src/i18n`：新增 `GeneralConfigPath` 与 `StartupNote*` 键，四门语言齐全。
- 文档：README / README.en 配置位置、PRD SYS-5、issue 模板路径说明。
