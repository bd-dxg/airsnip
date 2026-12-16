# ADR 0056：浏览器网页元素吸附（DOM 级下钻）

- 状态：已采纳（v1.1.4 开发期）
- 影响范围：`src/overlay/uia/worker.rs`、`src/overlay/snap/{mod,control,tests}.rs`、
  `src/overlay/wndproc/mod.rs`、`src/overlay/recapture.rs`、`examples/dom-probe.rs`、
  `docs/uia-probe.md`、PRD `CAP-6`
- 相关：ADR 0039（控件级捕捉）、ADR 0037（窗口吸附）、issue #269

## 背景

ADR 0039 交付了 UIA 控件级捕捉，覆盖记事本、资源管理器、任务栏、终端等程序。
但**浏览器里它一直只能吸到整块内容区**：按 F1 悬停在网页上，高亮框停在
`2512×1440` 那一整块，进不到按钮 / 输入框 / 卡片级（issue #269 的诉求）。

实测（Edge + GitHub 页面，`examples/uia-probe.rs` 同路径）：

```
(497,283) 层级 1 耗时 8ms 最深 2512x1440 ''[Intermediate D3D Window]
```

Chromium 的**网页 DOM 是能通过 UIA 拿到的**——它并不是「浏览器不给结构」。两个原因叠在一起：

1. **面积并列时选错了分支。** `BrowserRootView` 与 `Intermediate D3D Window` 是两个
   **面积完全相同**的兄弟节点，D3D 排在前面。`child_at` 的 `area < best` 判不出差别，
   于是选中 D3D；而 D3D 是合成层，`GetFirstChildElement` 直接返回空，下钻当场结束。
2. **深度上限 12 层不够。** Chromium 到按钮级的链是
   `BrowserRootView → NonClientView → BrowserFrameViewWin → BrowserView → MultiContentsView
   → Chrome_WidgetWin_1 → Document → …`，实测 **14–16 层**（GitHub issue 页最深一层是
   `91x28 ct=50000`「Preview: timeline options」）。
3. **「与窗口等大就停」在 Edge 最大化时提前中止。**（真机反馈补上的，Chrome 上看不出来）
   `query` 原有一道 `if c.2 >= frame.2 && c.3 >= frame.3 { break }` —— 意图是「与窗口等大的层
   没有信息量」，但用的是 `break`（**停止下钻**）而不是「跳过这一层」。Edge 最大化时
   `NonClientView` / `BrowserView` 与 DWM 扩展边框**完全等大**（2512×1440），于是刚进 L1 就
   断了，永远停在整窗。Chrome 是普通窗口，DWM 边框比内容大一圈（阴影），那条永不触发，
   所以只有 Edge 表现「完全不行」。

   修法：等大的层**不记进层级**，但 `cur = child` 继续往下——信息藏在下面，不在这一层。

## 决策

### 1. 面积并列时优先「还能继续下钻」的分支

`child_at` 改成：先收集所有含光标的候选，取面积最小的一组，**在这一组里逐个试
`GetFirstChildElementBuildCache`，第一个有子元素的胜出**；都试不出就取面积最小的那个
（它本身仍是一档有效层级）。

- 只在**面积相等的最小一组**里试，不跨组回退：跨组会把「更细」换成「更粗」。
- 最多试 `TIE_TRIES` = 4 个：同尺寸合成层实测只出现一两个，试太多是白花跨进程调用。
- 这是通用修法，不是 Chromium 特判——Edge 侧栏的
  `SidebarContentsSplitView` 三层同名同面积嵌套也是被它顺带解掉的。

### 2. 深度上限 12 → 16

按实测最大值（GitHub 页 16 层）留一点余量。深度上限是硬停条件，写小了表现为
「到某一层突然没有候选」，而不是报错，很难从现象反推。

### 3. 空结果主动补查 2 次（一次性定时器）

Chromium **收到第一次 UIA 请求才建无障碍树**（正好是 issue 说的「只在悬停那一下才要，
待机不碰」）。于是第一次对某个浏览器的查询常常返回 0 层（实测：无参数启动 Chrome，
第一次查 `MultiContentsView` 只有 6 层，走到 `Chrome_WidgetWin_1` 就断了；紧接着第二次
就稳定拿到 Document 与元素）。

旧逻辑对 0 层窗口用 `REQUERY_STEP_EMPTY` = 120px 的步长才重试，而**用户悬停不动时根本
没有下一次 `WM_MOUSEMOVE`** → 那一屏永远停在整块内容区。

现在：回包为空且当前仍是整窗候选时，用一次性 `SetTimer`（`RETRY_DELAY_MS` = 120ms，
`EMPTY_RETRY` = 2 次上限）补查。定时器到点仍校验「光标还在同一窗口 / 仍无选区 / 仍移动态」，
换窗口就作废。拿到层级后计数清零（滚到另一页还能再补）；用尽后退回 120px 步长——
**不引入轮询**，待机 CPU 红线不变。

### 3. 「与窗口等大」只跳过这一层，不停止下钻

原有 `if c.2 >= frame.2 && c.3 >= frame.3 { break }` 的意图是「等大的层没有信息量」，
但 `break` 用错了——信息在下一层，不在这一层。Edge 最大化时 `NonClientView` /
`BrowserView` 与 DWM 边框完全等大，一进 L1 就断，表现为「Edge 完全不行、Chrome 正常」。

这个 bug **只有真机反馈才能发现**：探针（`examples/dom-probe.rs`）的 `dig` 只做 `clip`
不比较窗口尺寸，所以探针一直能钻到底，看不出这个分支的存在。

### 4. 按层批量预取（issue #286 Phase 2 修订）

每展开一个节点改用 `BuildUpdatedCache(Element | Children)` + `ControlViewCondition`，
一次跨进程调用取回整层子元素（`GetCachedChildren`），取代逐兄弟
`GetNextSiblingElementBuildCache`（每个兄弟一次跨进程调用）。

- `NODE_BUDGET` 从「元素个数」改成「跨进程调用次数」：单层已一次取回，
  逐元素读缓存属性是本地开销，旧口径会在兄弟很多的容器上提前截断，回到 issue #286 的诉求。
- 并列分支探测选中的子元素时会把它的子元素留给下一层复用（不再重复跳进程）；
  探测超时错误上抛、不当作「没子元素」。
- 实测（Edge / LINUX DO，4 个采样点，同进程新旧对比）：新版 32–47ms vs 旧版 47–88ms，
  层级数与每层矩形**完全一致**；Chrome 首次建树从 159–219ms 降到 ~37ms。
  `examples/dom-probe` 同步改成新路径。
- 坑：没有子元素时 `GetCachedChildren` 返回空指针，windows-rs 表现为 `code == 0` 的
  `Err`（不是 `Ok(空数组)`），必须当空列表处理。

### 5. 不做的

- **不新增设置开关**：`control_snap` 已默认开、六个老程序天天在用，为浏览器另开一个
  开关只会多一层要在四门语言里解释的东西。默认开 + 直接生效。
- **不做托盘新手提示**：功能默认开、悬停即可见，不需要引导（issue 里那条建议的前提是
  「如果默认关」）。
- **不按进程特判 Chromium**：上面的修法在 Chromium / Edge 之外也成立，写 `if chrome` 只会
  让 Firefox / WebView2 各自再踩一次。
- **不枚举子窗口**：实测 DOM 的 provider 就在**顶层窗口自己那棵树**里
  （`MultiContentsView → Chrome_WidgetWin_1` 那条分支下面就是 `Document`），
  `Chrome_RenderWidgetHostHWND` 那个子窗口虽然也能单独查，但没必要走另一条路径。

## 备选方案

- **`ElementFromPoint`**：覆盖层铺满屏幕，全局命中永远命中它自己（ADR 0039 已否掉）。
- **临时关掉覆盖层再查**：样式翻转期间收不到鼠标消息，且与 worker 有竞态（同上）。
- **让用户开浏览器的 `--force-renderer-accessibility`**：实测**不需要**——Chromium 收到
  UIA 请求会按需启用，正是我们想要的「待机不碰」。
- **只加深度不加分支选择**：实测无效，D3D 那一层直接断，加多深都到不了 Document。
- **每次查询都枚举全部兄弟分支**：Chromium 一层几十个兄弟，跨进程调用会翻几倍，实测
  20ms → 110ms 已经够慢；只在等面积组里试是性价比最高的折中。

## 后果

- 更容易：悬停浏览器即可吸到按钮 / 输入框 / 卡片 / 表格单元格；滚轮仍能逐级退回
  「块 → 内容区 → 整窗」。
- 代价：
  - 单次查询从 7–16ms 涨到 **20–110ms**（首次对某个浏览器窗口 50–75ms）。仍在异步 worker
    里，UI 线程不阻塞；代价表现为「整窗先亮、几十毫秒后才收紧」的轻微切换感。
  - 文档类页面最深层可能是**一整段文本节点**（UIA 语义如此），滚轮往上退一层即可。
  - 「等大层只跳过不下钻」让一条本应存在的旧屏障失效：极端情况下会多跨几层与窗口等大的
    中间容器才碰到真正更小的元素。层数上限 16 与节点预算 400 仍然兜底。
  - **滚轮层级会比 DOM 实层浅几层**：等大的层不记进层级，所以从「第一个比窗口小的层」
    直接上溯到整窗，中间的容器层（如 Edge 的 `NonClientView` / `BrowserView`）不可选。
    截图常见需求（「要小一点 / 要整窗」）不受影响，真要中间粒度得拖手柄。
  - **补查配额只花在真的发出去的请求上**（`want_retry` 只读 / `take_retry` 才扣）：
    worker 正忙时（浏览器首次建树最常见）不会白花配额。
  - **Firefox 未测**（开发机没装）；Chromium / Edge **均真机验证通过**
    （集成测试 `web_element_drill_down_reaches_dom` 输出：Chrome 12–16 层、Edge 12–15 层，
    最深层为 `232x42` / `260x147` 这类按钮与卡片）。
  - 定时器 ID 多占一个（9），已进 `wndproc::tests::timer_ids_are_unique`。
- 新增状态：`snap::Snap::empty_retries`、`snap::RETRY_TIMER_ID`、`uia::drill::TIE_TRIES`。
- 树遍历从 `uia::worker` 拆到 **`uia::drill`**：前者是线程生命周期（COM 初始化、请求通道、
  回包唤醒），后者是纯遍历算法。两个职责本来就不该挤在一个文件里。
