# 57. 弹窗定位：按光标所在显示器的工作区计算，不用主屏尺寸

- 状态：已采纳
- 影响范围：`src/app/mod.rs`（`work_area_at`）、`src/app/popmenu/mod.rs`（`popup_origin`）、
  `src/settings/panel/window.rs`（创建时居中 / `fit_window` 夹边）
- 相关：SYS-1（托盘菜单）、CAP-5（DPI 缩放）、ADR 0028（贴图编辑窗口）、
  **ADR 0056 / PR #272**（同一根因的工具栏侧改动与 `overlay::monitors`）

## 背景

多屏下 `GetSystemMetrics(SM_CXSCREEN / SM_CYSCREEN)` **只描述主屏**。凡是
「弹窗位置 = 光标位置 + 用屏幕尺寸 clamp」的代码，写死用这两个值就必然把副屏上的窗口拽回主屏：

- 副屏在主屏左侧时，副屏的 x 区间是负数（如 `-1920..0`），clamp 到 `0..(主屏宽 - w)` 直接跨屏；
- 连「居中」也算错：`(主屏宽 - 窗口宽) / 2` 永远落在主屏，副屏点托盘弹出的设置窗口跑到主屏去。

同一个根因在工具栏侧还有另一种表现（选区跨屏时工具栏停在两屏接缝上），那部分决策在
**ADR 0056**；两边拆成两个 PR 是为了「一个 PR 一件事」，但口径必须一致：**工作区只用来夹位置，
不参与「放上还是放下」这类方向决策**——那条判定的单一来源写在 ADR 0056 §3，这里不重复定义。

## 决策

### 1. 点 → 显示器，一律走 `GetMonitorInfoW` 的 `rcWork`

`app::work_area_at(x, y)` = `MonitorFromPoint(MONITOR_DEFAULTTONEAREST)` + `GetMonitorInfoW` 的 `rcWork`。

返回 `rcWork` 而不是 `rcMonitor`：任务栏（底 / 顶 / 左 / 右）与停靠的 AppBar 都已被系统扣掉，
不需要自己猜任务栏在哪一边；否则置顶任务栏时菜单与设置窗口会被画到它底下。

矩形 → 显示器的版本（`overlay::monitors::work_area_for`，按**相交面积最大**选屏）在 ADR 0056 里，
这里只处理「点」。

### 2. 定位逻辑必须是纯函数

`popmenu::popup_origin(pt, w, h, work) -> (i32, i32)`：右键位置与翻转 / 夹取都不依赖窗口状态，
副屏的负坐标区间可以直接单测（真实多屏环境的 CI 不具备）。

设置窗口同理，`panel::window` 的居中与夹边各有纯函数，`unsafe` 里只做 `GetCursorPos` /
`GetWindowRect` 取参和 `SetWindowPos` 落位。

### 3. 夹取的退化档：工作区比窗口还窄时贴左上

`clamp(work.left, (work.right - w).max(work.left))`——两个值相等时贴左 / 贴上，
右侧溢出而不是 clamp 成负数（`i32::clamp` 在 `min > max` 时会 panic，`.max` 这层是必需的兜底）。
已知边界：侧边任务栏把工作区压得很窄时菜单会溢出右边缘，与 ADR 0056 里工具栏的取舍一致。

### 4. 查询失败不阻断功能

`MonitorFromPoint` / `GetMonitorInfoW` / `GetCursorPos` 任一失败：位置取主屏尺寸兜底、
或按 `(0, 0)` 所在屏处理。宁可定位不准也不能让托盘菜单弹不出来。

## 后果

- 托盘右键菜单与设置窗口在任意一块屏上都留在本屏；主屏 / 副屏左右上下排列均成立。
- 工程侧多了一条约束：新增窗口定位代码时**不许**再出现 `GetSystemMetrics(SM_CXSCREEN/SM_CYSCREEN)`
  这类「屏幕尺寸」（主屏专用），要用就用 `work_area_at` / `work_area_for`。改完后全仓这两个常量
  只应出现在 `work_area_at` 的兜底分支里。
- 只改变「窗口出现在哪块屏」，不改变窗口在其所在显示器内的相对摆放（菜单仍贴光标左上方、
  设置窗口仍居中）。
