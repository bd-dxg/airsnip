# AirSnip（轻截）开发指南

## 项目概览

轻量原生截图与标注工具（Windows 11，Rust + windows-rs，纯 CPU 渲染），面向无独显迷你主机。目标：常驻 ≈0 开销、触发即用、框选/箭头/文本/高斯模糊/高亮标注、长截图、贴图。

软件名 **AirSnip（轻截）**：展示层用 `AirSnip` / `AirSnip 轻截`，技术标识（crate、exe、仓库、配置目录、任务计划、窗口类、文件名前缀）一律小写 `airsnip`。改名决策见 `docs/adr/0014-rename-to-airsnip.md`。

完整需求见 `screenshot-tool-PRD.md`，架构决策见 `docs/adr/`，发布说明见 `docs/release-notes/`。

## 项目状态

- 当前版本 **v1.2.3**（功能 · 正式，未签名 ADR 0058）：`Ctrl` 拖动标注复制副本（ADR 0062，#304）、贴图二次编辑屏幕左下角操作提示（ADR 0063，#302）、长截图状态条「贴图」按钮（#303），并修复编辑模式双击恒为保存到贴图。上一版 v1.2.2（窗口与控件级吸附修复与提速）、v1.2.1（静默自动更新 + 吸色开关）、v1.2.0（吸色器 / 浏览器元素吸附 / 首屏快捷键提示）。
- 待做：多屏混合 DPI 测试（当前无多屏环境，暂跳）。
- 各功能的实现细节、踩坑、实测数据与迭代史见对应 ADR 与 `docs/release-notes/`，不写进本文件。

## 关键约束速查（按主题）

完整背景查对应 ADR；这里只留必须遵守或最容易踩的结论。

| 主题 | 决策文档 | 一句话约束 |
| --- | --- | --- |
| 权限 | ADR 0003 / 0048 | manifest 用 `highestAvailable`，不得改回 `requireAdministrator` 或 `asInvoker`；未提权启动弹一次托盘气泡；自启 `/RL` 跟随权限，用任务计划不用 HKCU Run |
| CRT 链接 | ADR 0021 | 禁止移除 `.cargo/config.toml` 的 `+crt-static`（去掉会缺 `VCRUNTIME140.dll`） |
| 长期形态 | ADR 0035 | 不把截图内容发往任何外部服务；OCR/翻译已撤销（旧实现留 ADR 0022），不要恢复 |
| 配置容错 | ADR 0047 | `Config::load` 失败会 `unwrap_or_default()` 重置全部设置；枚举 / 自定义类型必须手写容错反序列化，未知值回落默认 |
| 配置位置 | ADR 0067 | 配置固定跟随 exe 同目录（便携），不设开关；不可写回退 `%APPDATA%\airsnip`；旧 `%APPDATA%` 配置首次启动原样复制（保留旧文件）；更新暂存同目录 `update\` |
| 设置面板布局 | ADR 0068 | 窗口 840×552；通用页开关与外观页主题 / 缩放为多列网格（列数按量宽自适应、上限 4、行高 46；控件紧跟标签右侧 `CELL_GAP`，不贴格子右缘）；语言下拉 / 日志按钮 / 配置路径仍整行 |
| 覆盖层画布 | ADR 0028 / 0059 | 覆盖层画布坐标 ↔ 屏幕坐标统一走 `annotate::output::to_screen`；贴图编辑模式选区锁定（`locked_selection`）且 `bar_limit` 传 `None` |
| 多屏定位 | ADR 0059 / 0060 | 工具栏、尺寸提示、托盘菜单、设置窗口都按光标所在显示器的 `rcWork` 夹取，禁用 `SM_CXSCREEN`；工作区只夹位置，不参与「放上还是放下」的方向决策 |
| 界面缩放 | ADR 0016 | 界面按光标所在显示器缩放（`Ui::resolve`）；标注内容（线宽 / 字号 / 文字）不缩放，那是导出内容 |
| 默认工具 | ADR 0036 | 框选完默认移动态；不记忆上次工具；绘制态由用户显式切工具 |
| 工具栏交互 | ADR 0033 / 0054 | 隐藏 ≠ 禁用（纯视觉偏好，快捷键照旧）；框选/拖手柄/平移选区期间整条工具栏不绘制且无开关，松手必须显式同步显隐 |
| 取消语义 | ADR 0027 | 默认「连按两次 Esc / 右键退出」，不弹系统确认框；分层回退：取色面板 → 线型下拉 → 徽标下拉 → 字体面板 → 输入 → 确认 → 退出 |
| 覆盖层淡入 | ADR 0038 | 分层窗口只在淡入 ~120ms 期间存在，收尾立即摘 `WS_EX_LAYERED` 并整屏重绘；不常驻分层合成 |
| 首屏提示 | ADR 0057 / 0055 / 0063 | 首屏快捷键提示固定左下角、无选区时显示、鼠标压上整块隐藏、不做让位动画，开关 `[ui] key_hints`；贴图二次编辑整个过程中同一套行表改为虚拟屏幕左下角独立穿透浮窗（保存到贴图 / 撤销 / 取消编辑），不占贴图区域，编辑模式双击恒为保存到贴图；取色浮层同理有 `[ui] color_picker`，读冻结帧 `original` 并反预乘，方向键微调只在无选区且无选中时生效 |
| 窗口吸附 | ADR 0037 | Z 序枚举 + `DWMWA_EXTENDED_FRAME_BOUNDS`；过滤不可见 / 最小化 / cloak / 零尺寸 / 桌面壳窗口类，并跳过 `WS_EX_TRANSPARENT` 与 `alpha = 0` 的分层窗口 |
| 控件级捕捉 | ADR 0039 / 0056 | 异步 worker + `CUIAutomation8` 200ms 超时；命中走 `ElementFromHandleBuildCache`（不用 `ElementFromPoint`）；最粗一档永远是整窗；浏览器 DOM 下钻深度上限 16、等大层跳过但不 break、空回包用一次性 `SetTimer` 重试（不引入轮询） |
| 标注对象 | ADR 0023 / 0030 | 矢量对象叠加 + 脏矩形局部重绘；圆角是对象内控制柄（ADR 0010）；线型三档（ADR 0042）；渐变走 OKLab 闭合描边（ADR 0043）；徽标 `Badge::{Num,Check,Cross}` 符号矢量描边不占编号（ADR 0045）；填充开关按当前工具或选中对象判定 |
| 删除对象 | ADR 0032 | 仅键盘 `Del` / `Backspace`（硬编码，不进键帽表），不加重排；删最后一个聚光对象时必须整选区重绘 |
| 文本 | ADR 0004 / 0034 / 0049 / 0050 / 0066 | 文本自绘（DirectWrite）；输入态按键先给 `on_text_key`；IME 坐标用**客户区坐标**；自动换行宽度固化在对象 `wrap` 上；剪贴板只做全选/无两态（不做任意区间选区），`Ctrl+C` 全局语义仍是复制截图并退出；文字描边（第二行按钮、默认关、随字号 8% 自动反色、不参与包围盒与折行） |
| 水印 | ADR 0051 | 第 11 种标注对象，`baked_selection` 是唯一输出出口；框即尺寸，平铺框 = 整个选区；预旋转内容块缓存 + 手写预乘合成 + 低分辨率预览；文字在透明层必须预乘 source-over（禁止 alpha 写死 255）；旋转仅水印有；不存 `[water]` 配置 |
| 快速输出 | ADR 0041 / 0040 | 快速保存 `Alt+S` 后台落盘，模板预览与保存共用同一渲染器；`F` 全屏 / `R` 上次区域只选不完成，只记用户手动确定的选区；`Ctrl+S` 另存为 |
| 贴图 | ADR 0028 | `WS_EX_TOPMOST` + `WS_EX_TOOLWINDOW` 分层窗口，静止时禁止任何重绘；编辑模式复用覆盖层并锁定选区 |
| 多屏 HDR | ADR 0024 | 混合 HDR/SDR 时按输出逐屏处理（HDR 走 DDA + 色调映射，SDR 走 BitBlt），画布不得留黑 |
| 长截图 | ADR 0044 / 0046 | 纯手动滚动 + `Enter` 收尾，失败可撤销最后一段；日志**默认常开**写 `%TEMP%\airsnip\`（4MB 轮转），但测试中不写（`debug::enabled() = !cfg!(test)`） |
| 自启查询 | ADR 0052 | 状态查询走 Task Scheduler COM（`ITaskService`，STA，`State`/`Enabled`），建/删仍用 `schtasks.exe`；拿不到权限报 `Unknown`，不假装「关」 |
| 自动更新 | ADR 0018 / 0061 | 清单 ed25519 验签优先于所有字段；三档 `update_mode`（默认 `silent`）——静默下载到 `%APPDATA%\airsnip\update\`，仅在用户退出或下次启动时交接替换；私钥 `%USERPROFILE%\.airsnip\update.key` 绝不入库 / 日志 / 外传，CI 放 secret `UPDATE_KEY_HEX` |
| 快捷键 | ADR 0031 / 0036 / 0040 | 再次截图只在覆盖层线程内注册，贴图编辑不注册；`Del`/`Backspace` 与取色 `C`/方向键硬编码不进键帽表；热键冲突按目标行粒度检测 |
| 国际化 | ADR 0047 | 用户可见文案必须进四语语言表（编译期嵌入、`match` 无 `_` 兜底）；布局按量宽自适应，不写 `if lang`；日志 / 断言 / 测试名 / 技术标识不翻译；`scripts/check-i18n.ps1` 迁移范围必须为 0 |
| 发布 | 见常用命令 | tag 必须与 `Cargo.toml` 版本一致；含 `-` 为 pre-release 且不上传 `latest.json`；说明取 `docs/release-notes/v{版本}.md`，缺失即失败 |
| 测试包 | ADR 0065 | tag 为 `v{版本}-{后缀}`（如 `v1.2.3-issue313`）走 CI 预发布，不传 `latest.json`；打包注入 `AIRSNIP_TEST_*`（打包日 +10 天到期），到期后启动弹窗、确定后打开官网下载页并退出；标题标「测试版」；不删文件、不隔离配置；一键发：`scripts/release-test.ps1 -Issue <号>` |
| 长截图日志 / 反馈 | ADR 0046 / SYS-8 | 长截图日志不含密码、可删；「我要反馈」只写纯文本到剪贴板，不收集用户名 / 保存路径 / 截图内容 |

## 技术栈

- 语言：Rust 1.98（edition 2024）
- 系统 API：`windows` crate（windows-rs 0.62.2）
- 渲染：`tiny-skia` 0.12（纯 CPU 矢量绘制）+ DirectWrite 文本栅格化
- 配置/编码：`serde` + `toml`、`png`
- 链接：**静态链接 MSVC 运行时**（`.cargo/config.toml` 的 `+crt-static`，ADR 0021）——发布 exe 不依赖 VC++ Redistributable

## 常用命令

- 编译检查：`cargo check`
- 运行：`cargo run`（GUI 桌面程序，需 Windows 桌面会话；启动后托盘常驻，F1 截图 / F3 贴图）
- 构建发布版：`cargo build --release`（已配 `lto="fat"`、`opt-level="z"`、`panic="abort"`、`strip=true`）
- 测试：`cargo test`（`--ignored` 的是需手动触发的集成测试：真实网络请求、发布清单验签闭环、线上 Release 端到端；**不写用例数量**，看 `cargo test` 输出即可）
- 格式化检查：`cargo fmt --check`（提交前必须通过）
- 性能采集：`scripts/perf-capture.ps1`（热键延迟 + 帧耗时，需管理员）与 `scripts/perf.ps1`（待机 CPU/内存）；报告见 `docs/perf-m5.md`
- 打包发布：`scripts/package.ps1`（构建 release → 校验体积/图标/PE 导入表 → 输出 `dist\airsnip-v{版本}-win-x64.zip` 与自动更新用的 `.exe`）
- 生成更新清单：`scripts/gen-latest-json.ps1 -Notes "说明"`（算 SHA-256 → 调 `update-sign` 签名 → 输出 `dist\latest.json`，需先跑 package.ps1）
- 更新密钥：`cargo run --example update-keygen`（私钥写 `%USERPROFILE%\.airsnip\update.key`，公钥打印出来填进 `UPDATE_PUBKEY_HEX`）
- 许可证与依赖检查：`cargo deny check`（配置在 `deny.toml`；依赖变更后重跑 `scripts/gen-third-party.ps1` 更新 `THIRD-PARTY.md`）
- 界面文案扫描：`powershell -NoProfile -File scripts/check-i18n.ps1`（已迁移范围内必须为 0；见 ADR 0047）
- 发布（CI）：改版本号 → 写 `docs/release-notes/v{版本}.md` → 合并 → 打 `v{版本}` tag 推送；tag 必须与 `Cargo.toml` 一致；tag 含 `-` 为 pre-release 且不上传 `latest.json`；签名用仓库 secret `UPDATE_KEY_HEX`。
- 发布测试包（ADR 0065）：`pwsh -File scripts/release-test.ps1 -Issue <号>`（等价于打 tag `v{版本}-issue<号>` 推送，CI 自动建预发布并评论到 issue）；打包日 +10 天到期，到期后启动弹窗、点确定打开官网下载页并退出；标题标「测试版」。
- 官网同步（自动）：发版打完 `v{版本}` tag 后立刻通知 Dagu 监测本次「发布」工作流的 run：先用 `gh run list -R bd-dxg/airsnip -w release.yml -b v{版本} --limit 1 --json databaseId --jq '.[0].databaseId'` 拿到 run id（刚推完 tag 可能还没出现，稍后重查），再调 Dagu MCP 工具 `dagu_execute action=start name=airsnip-site-release-sync params={run_id:"<databaseId>"}`（想在当前会话收到完成回传就用 `dagu_submit`）。Dagu 会用 `gh run watch` 等它跑完、用 `gh run view` 校验是「发布」工作流且结论为 success（预发布 tag 含 `-` 跳过），成功后自动把官网 `D:\code\front-end\airsnip-site` 升到该版本并部署；不用手工改官网，也不用在会话里干等。

## 开发流程（AI 驱动约定）

1. **验证在代码提交之前**：改动完成后先停在本地工作区，让用户实际运行验证（界面 / 交互类必须看到效果）；用户明确确认后才 `git commit` / push / 建 PR。不要未经确认就提交，更不要一轮改动产生多次提交、多个 PR，或自动合并、关 issue。
2. 按里程碑推进（PRD §7：M0 → M5，二期另行），每次只实现当前里程碑需求，不做投机性代码。
3. 实现功能前先同步文档：不可逆/高杠杆决策记入 `docs/adr/NNNN-*.md`；需求变更落在 PRD 对应编号。
4. 每个源文件保留头部 `SPDX-License-Identifier: GPL-3.0-only`。
5. 引入新依赖前确认许可证与 GPL-3.0-only 兼容，并说明用途。
6. `windows` crate 按需开启 features，不一次性全量开启。
7. **合并用 squash，且提交标题自带 PR 号**（与历史一致：`…（ADR 0044） (#199)`）：
   ```powershell
   gh pr merge <n> --squash --delete-branch --subject "<同 PR 标题> (#<n>)" --body ""
   ```
   本仓库 squash 消息模板是 `COMMIT_OR_PR_TITLE` + `COMMIT_MESSAGES`，**但传 `--subject` 会整体覆盖模板、`(#N)` 不再自动追加**；`main` 分支保护不开 force push（`allow_force_pushes=false`、`enforce_admins=true`），漏了就改不回来，只能将错就错。反之若不传 `--subject`（让模板生效），标题取“分支上唯一 commit 的标题”，而 commit 标题在建 PR 前就固定了、写不进 PR 号，所以推荐前者。

## 代码约定

- 目录结构固定为 PRD §6.2 模块划分：`app/`、`capture/`、`overlay/`、`pin/`、`editor/`、`render/`、`longshot/`、`output/`、`settings/`、`theme/`。
- **单文件源码 ≤300 行**（硬性；`#[cfg(test)]` 测试块不计入）。超出时按职责拆出子模块（如 `overlay/` 下的 `wndproc/geometry/surface/cursor/selection/interaction/annotate/toolbar/`），子模块内 `pub(super)` 共享父模块实现。
- 模块 doc 注释中标注对应需求编号（SYS-1、CAP-2、EDT-1…），便于追溯。
- 标注采用矢量对象模型（底图不变，对象列表叠加），渲染用脏矩形局部重绘。
- 所有坐标统一为物理像素（Per-Monitor V2 manifest）。
- 界面文案必须进语言表（I18N-2 / ADR 0047）：新增 / 修改用户可见文案改 `src/i18n/{zh_hans,zh_hant,en,ja}.rs`，不要在源码里写中文字面量；日志（`eprintln!`）、`assert!` / `expect` 说明、测试用例名、技术标识不翻译。提交前跑 `scripts/check-i18n.ps1`（已迁移范围必须为 0）。
- 加一门语言 = `src/i18n/xx.rs` 一个文件（各区域一个 `match`）+ `Lang` 一个变体 + `ui_family` 一行 + `LangPref` 一个变体；**不要在布局里写 `if lang`**（列数 / 行高按量宽自适应，见 ADR 0047 §5）。
- **界面字号不得偏小**（维护者反复反馈，已踩至少两次）：
  - 用户要读的**主数据**（色值、尺寸、坐标）≥ **16**，重要数据（取色色值）**18～20**；
  - **次级正文**（说明、坐标、按键提示）≥ **15**，不得用 11～12 那一档；
  - **禁用态**色（`icon_dim`）只能用于真正禁用 / 占位的元素，**不得拿来画正文**——它的 alpha 在两种主题下都只有 65～70，看起来就是「字太小太淡水」。
  - 新增弹窗 / 浮层 / 面板时先写「最小字号」断言测试（参考 `picker::draw::tests::fonts_are_not_tiny`），再调布局。
- **一次只动一个需求的改动面**：新增功能发现既有的无关问题（如某处配色 / 字号不对），在当前分支一并修可以，但必须在汇报里单独列出来，不能静默夹带。

## 性能红线（必须守住）

- 待机 CPU 0%（无轮询、无定时器，长截图期间除外）
- 待机内存（Private Working Set）≤ 15 MB
- 热键到覆盖层显示 ≤ 150 ms（1080p）/ ≤ 250 ms（4K）
- 交互 ≥ 60 FPS，不依赖 GPU 合成

## 注意事项

- 无 GPU 可用：模糊、缩放、重采样等重操作需盒式近似 + 局部缓存 + 低质量预览，禁止全帧逐像素重算。
- 全局热键 F1/F3 会抢占其他程序按键，设置面板必须给出提示；注册失败要检测并提示冲突。
- 长截图（M4）是最大风险点：纯手动滚动（自动滚动易误判到底，已移除），拼接要处理固定区域（页眉/页脚），失败提供撤销最后一段入口。
- 贴图窗口用 `WS_EX_TOPMOST | WS_EX_TOOLWINDOW` 分层窗口，窗口静止时禁止任何重绘。
- 自动更新私钥（`%USERPROFILE%\.airsnip\update.key`）**绝不入库、不进日志、不外传**。
- 发布前跑 `cargo deny check`（配置 `deny.toml`）；依赖变更后用 `scripts/gen-third-party.ps1` 重新生成 `THIRD-PARTY.md`。
