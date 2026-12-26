# ADR 0068：设置面板加宽与通用 / 外观页网格排布（issue #325）

## 状态

已采纳。

## 背景

设置面板窗口 720×552（约 1.30:1），比例接近正方形；「通用」页 11 行里 8 个开关每行一个，
竖排占满整页、空间浪费明显；「外观」页 9 行单选同样每行一个。面板高度 552 由关于页
（赞赏码 200px 块 + 底部提示条）决定，只压缩通用页不会让窗口变扁。

## 决策

### 1. 窗口加宽到 840（高仍 552）

- `controls::W` 720 → 840，宽高比约 1.52；导航栏宽、行高、关于页（含赞赏码块与提示条）不动。
- 副作用：工具栏页列数按量宽自适应：内容区变宽后英文本可升到 5 列，但单元格内新增
  `CELL_GAP`（见 §2）后英文 / 日文仍为 4 列、中文 5 列；相关测试预期同步。

### 2. 通用页：8 个开关多列网格

- 开机自启、连按两次 Esc / 右键退出、贴图位置、双击动作、窗口吸附、控件级捕捉、
  首屏快捷键提示、屏幕吸色 8 个开关排成多列网格（`controls/grid.rs` 的 `grid_rows`，
  行主序、保持现有顺序）。
- 列数按当前语言最长标签量宽自适应，上限 4 列（`GRID_MAX_COLS`），不写 `if lang`；
  动态文案（贴图位置 / 双击动作）的两态都参与量宽。
- 单元格行高固定 46px（`ROW_H`），复用工具栏页的单元格几何（`mk_toggle_cell` 泛化为
  `mk_cell(kind, ...)`，支持 Toggle / Radio），整格可点。控件（开关 / 单选圈）紧跟标签右侧
  （`CELL_GAP` = 10px），不贴格子右缘：贴右缘会让控件离右邻标签更近、分不清归属
  （issue #325 截图反馈）；加宽后工具栏页英文 / 日文列数因此仍为 4 列、中文 5 列。
- 语言下拉、长截图日志按钮、配置文件位置（宽行只读）仍各占整行，排在网格之后。

### 3. 外观页：主题一行三格 + 界面缩放六项网格

- 主题三选（跟随系统 / 浅色 / 深色）按同一网格规则占一行三格；
  界面缩放六项（自动 / 100% / 125% / 150% / 175% / 200%）用同一规则排成两行；
  不新增分组标题。

## 影响

- `src/settings/panel/controls.rs`：`W` 840、`CELL_GAP` 10、声明 `mod grid / grid_pages / grid_tests`。
- `src/settings/panel/controls/grid.rs`（新增）：网格引擎 `grid_columns`（量宽自适应）、
  `cached_columns`、`grid_rows`、`content_span`、`GRID_MAX_COLS`。
- `src/settings/panel/controls/grid_pages.rs`（新增）：通用页 / 外观页的格子清单与排布。
- `src/settings/panel/controls/grid_tests.rs`（新增）：四语 × 四缩放单元格容纳（至少 2 列）、
  通用页多列同行、控件紧跟标签的回归测试。
- `src/settings/panel/controls/layout.rs`：`mk_toggle_cell` → `mk_cell(kind, ...)`，控件紧跟标签
  右侧 + `cell_label_w` 量宽缓存；`toolbar_layout.rs` 同步调用与列数计算。
- `src/settings/panel/controls/sections.rs`：通用页 / 外观页改为调用 `grid_pages`。
- 既有测试同步：通用页行集合顺序、工具栏页列数预期（英文 4 / 日文 4 / 中文 5）。
- ADR 0067 §4 中通用页行数与内容高的表述同步。
