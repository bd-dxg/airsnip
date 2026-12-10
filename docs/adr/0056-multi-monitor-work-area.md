# 56. 多屏定位：一律按「所在显示器的工作区」计算，不用主屏尺寸

- 状态：已采纳
- 影响范围：本 PR 为 `src/app/mod.rs`（`work_area_at`）、`src/app/popmenu/mod.rs`、`src/settings/panel/window.rs`；
  工具栏侧（`src/overlay/monitors.rs`、`src/overlay/toolbar/layout.rs`）在配套的工具栏 PR 里
- 相关：CAP-5（DPI 缩放）、EDT-7 / EDT-16（工具栏布局）、ADR 0028（贴图编辑窗口）、SYS-1（托盘菜单）

## 背景

多屏下 `GetSystemMetrics(SM_CXSCREEN / SM_CYSCREEN)`（以及 `SM_XVIRTUALSCREEN` 之外的同类「屏幕尺寸」API）
**只描述主屏**。凡是「弹窗位置 = 光标位置 + 尺寸 clamp」的代码，写死用这两个值就必然把副屏上的窗口拽回主屏：

- 副屏在主屏左侧时，副屏的 x 区间是负数（如 `-1920..0`），clamp 到 `0..(主屏宽 - w)` 直接跨屏；
- 工具栏按「整个虚拟桌面」取边界时，选区横跨两屏会停在两屏接缝上，一半左屏一半右屏
  （两屏缩放不同时更明显：左半 100%、右半 150%，看起来像被切开）。

两处是同一个根因，但彼此独立，按「一个 PR 一件事」拆成了两个 PR；决策这里一次写清，
免得后续修一侧时另一侧再次分叉（拆分前的合并版就踩过：工具栏用了工作区底边、信息文字仍用虚拟屏高，
两边对「文字放上还是放下」得出相反结论，直接叠在一起）。

## 决策

### 1. 需要「这块屏」时，一律走 `GetMonitorInfoW` 的 `rcWork`

- 点 → 显示器：`app::work_area_at(x, y)`（`MonitorFromPoint(MONITOR_DEFAULTTONEAREST)`）。
- 矩形 → 显示器：`overlay::monitors::work_area_for(sel)`（`MonitorFromRect`，取**相交面积最大**的那块；
  该模块在配套的工具栏 PR 里引入）。
- 返回的都是 `rcWork`：任务栏（底部 / 顶部 / 左侧 / 右侧）与停靠的 AppBar 都已被系统扣掉，
  不需要自己猜任务栏在哪一边。

### 2. 坐标口径跟着调用方走

- 覆盖层内的选区是**虚拟桌面坐标**（原点 `SM_XVIRTUALSCREEN`），转换由 `monitors` 负责。
- 贴图编辑（ADR 0028）是小窗口，选区是**客户区坐标**：这种地方一律传 `None`，
  不去查显示器（否则 `(100, 300)` 这种客户区坐标会落到隔壁屏上）。

### 3. 「放上还是放下」的判定只有一处口径

`info_text_below` 的 `screen_h` 参数必须与 `geometry::text_rect` 同源（都是虚拟屏高）。
工作区只用来**夹位置**，不参与方向决策；否则文字与工具栏会各按各的判断落到同一侧。

## 后果

- 工具栏、托盘菜单、设置窗口在任意一块屏上都留在本屏；跨屏选区不再出现「一半一半」的工具栏。
- 工程侧多了一条约束：新增窗口定位代码时**不许**再出现 `GetSystemMetrics(SM_CXSCREEN/SM_CYSCREEN)`
  这类「屏幕尺寸」（主屏专用），要用就用 `work_area_at` / `work_area_for`。
- 已知边界（不是本文引入的）：工具栏宽度接近 1280×720@200% 的上限，侧边任务栏把工作区变窄后
  更容易贴边溢出；此时按「贴左、右边溢出」处理，至少按钮还点得到。
