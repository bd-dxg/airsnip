# 52. 自启状态查询改用 Task Scheduler COM API（不再读任务文件 XML）

- 状态：已采纳（v1.1.1 之后）
- 影响范围：`src/app/autostart/task/mod.rs`、`src/app/autostart/task/tests.rs`、
  `src/app/autostart/mod.rs`（文档口径）、`src/i18n/**/settings.rs`（一条文案改名与改文）、
  `Cargo.toml`（新增 `Win32_System_TaskScheduler`、`Win32_System_Variant` 两个特性）
- 相关：SYS-4、issue #242、PR #245（被本文替换的上一版实现）、ADR 0003 / 0048（任务计划与 `/RL`）

## 背景

PR #245 把「只看 `schtasks` 退出码」改成「读 `%SystemRoot%\System32\Tasks\airsnip`
再解析 XML」。它修对了问题（被禁用 / 路径失效现在看得见），但依赖两个**未文档化**的东西：

1. **任务计划的磁盘布局**——`System32\Tasks\<名字>` 是实现细节，微软随时可以换存储方式；
2. **`<Enabled>` 出现在哪**——真实任务文件里有两处：`<LogonTrigger>/<Enabled>`（偏移 367）
   与 `<Settings>/<Enabled>`（偏移 1269）。取错就把「任务被禁用」判成启用，
   而这正是该功能要解决的两种成因之一。

上一版靠「先框出 `<Settings>` 区间再在里面找 `<Enabled>`」绕开了第 2 点，并配了单测。
但这种正确性建立在「我们猜对了服务写 XML 的顺序」之上：换台机器、换种安全软件、
任务被第三方工具重建过，假设都可能不成立，而且失败时是**静默误判**（不是报错）。

`IRegisteredTask::State` 直接把这件事变成枚举：`TASK_STATE_DISABLED` 就是被禁用，
`TASK_STATE_READY` 就是就绪。不依赖文本，没有歧义。

## 决策

### 1. 查询链：`ITaskService` → `GetFolder("\\")` → `GetTask("airsnip")` → `State`

- COM 初始化沿用 `overlay/uia/worker.rs` 的写法（`CoInitializeEx(MTA)` + `CoCreateInstance`），
  带一个「`RPC_E_CHANGED_MODE` 就不重复反初始化」的守卫（同 `app/filedlg.rs`）。
- **要先开 `Win32_System_Variant`**：`ITaskService::Connect` 的签名是四个 `VARIANT`
  （空 = 连本机、当前账户），只开 `Win32_System_TaskScheduler` 时 vtable 里那一格是
  `usize` 占位，方法根本不存在。
- 其余信息仍走 COM：`Definition().Triggers()` 找 `TASK_TRIGGER_LOGON`、
  `Definition().Actions()` 找 `TASK_ACTION_EXEC` 的 `IExecAction::Path`。
  两者合起来才判得完三种成因（禁用 / 路径失效 / 缺触发器）。
- **只有写入仍用 `schtasks.exe`**：建 / 删的成功与否退出码就够，改走 COM 的 `RegisterTask`
  要自己拼 XML 或维护一整套 `ITaskDefinition`，没有收益。真实性由回读验证（`query()`）负责。

### 2. 「拿不到」与「没开」必须分开

`on_error` 只把 `ERROR_FILE_NOT_FOUND` / `ERROR_PATH_NOT_FOUND` 映射成 `NotSet`，
其余一律 `Unknown`（附原因文案）。这是 ADR 0048 那条线的延续：标准用户下
`Connect` 可能被拒、组策略可能禁用任务计划服务，把权限错误显示成「关」会让用户
以为自启没开、反复点开关。

真机上验证过：任务不存在 → `NotSet`；存在的任务 → `Disabled` / 路径失效各自对上
（本机的 `slg-ensure` 是 `Disabled`，`Clash Verge` 是路径失效，两个都对）。

### 2.5 启用与否读 `Enabled()`，不从 `State` 推

第一版只看 `State == TASK_STATE_DISABLED`，其余一律当「启用」，包括
`TASK_STATE_UNKNOWN`。而文档对这个值的定义就是 "The state of the task is unknown."
——把「不知道」当成「知道」，恰好违反了本模块自己的红线。

现在：`State` 只用来区分「被禁用」与「运行态」（`READY` / `RUNNING` / `QUEUED`），
**配置态一律读 `IRegisteredTask::Enabled()`**。`!Enabled() || State == DISABLED` 才判
`Disabled`；`State == UNKNOWN` 而 `Enabled` 为真时报 `Unknown`（不报 `Ok`）。
本机实测两者一致：`slg-ensure` = `State 1 / Enabled 0`、`airsnip` = `State 3 / Enabled -1`。

### 3. 测试：删掉 XML 解析用例，改成状态映射 + 真机集成

原来的六条 `parse_task_xml` 用例随实现一起删除——继续喂手写 XML 只是重复验证
我们自己发明的前提。现在：

- 纯函数 [`classify`] 的状态映射 11 条：禁用优先于一切、`State` 与 `Enabled` 任一条成立
  都判禁用、路径大小写、缺触发器、空命令、运行态不算禁用、**`UNKNOWN` 不判 `Ok`**、
  引号剥离；
- 3 条 `#[ignore]` 真机用例：真实任务、任务不存在（守 `NotSet` 分流）、
  `airsnip` 任务存在时能读出具体状态。`cargo test -- --ignored autostart` 手动跑。

`query()` 内部拆出一个 `query_named(name)`，只为了「查一个必定不存在的名字」这条
真机用例；对外仍是 `query()`。

另两条同类修正：**`exe_path()` 为空时在查询入口就报 `Unknown`**（否则会给出
`expected: ""` 的路径失效，弹框后半句是空的，与 `set_autostart` 的口径也不一致）；
**`exec_command` 不再吞掉 COM 错误**——「没有 exec 类型的 action」给空串，
「有 action 但读失败」上抛。两者都报「任务里没有可用的启动命令」的话，用户去任务
计划程序里一看明明有命令，排障方向直接跑偏。

### 4. 文案：`AutostartStateUnreadable` → `AutostartStateQueryFailed`

旧键说的是「任务**文件**读不出来」，COM 之后没有文件可读，改键名并列新译文
（`任务状态查不到（可能被系统策略限制或该账户无权查询任务计划）`，四语齐全）。
`AutostartState` 枚举与 `describe()` 的结构不变。

## 影响

- 更容易：状态判定不再依赖任何未文档化的布局 / 文本；`<Enabled>` 两处的歧义消失；
  查询是一次 COM 往返（实测本机 2–5ms，比 `schtasks` 子进程快）。
- 更难 / 已知边界：
  - 多了一个 COM 依赖点，`CoCreateInstance(&TaskScheduler)` 失败（极罕见）时只能报 `Unknown`；
  - **非提权进程读管理员账户的任务可能被拒**（取决于任务的 ACL），被拒时报 `Unknown`
    而不是假装知道。本机实测过：Medium 完整性级别的普通用户能读到 `\airsnip` 以及
    `slg-ensure` / `Clash Verge` / `ThemeEvent` 的 `State` 与 `Enabled`，所以「一定读不到」
    不成立，只写成可能；
  - `State` 只用来区分禁用 / 运行态，**启用与否一律读 `Enabled()`**：`TASK_STATE_UNKNOWN`
    的文档定义就是「状态未知」，拿它当「启用」等于把「不知道」写成「知道」（审查 P2）；
  - 已发布的 v1.1.1 及更早版本仍用旧实现，本次改动随下一个版本生效。
