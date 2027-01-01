# ADR 0069：设置面板引入分组标题与分段控件（UI 重设计·外观页）

## 状态

已采纳（v1.2.4 开发期）。

## 背景

维护者重新设计了设置面板，9 个页面的视觉稿见 `C:\Users\bddxg\Downloads\airsnipUI`。
新设计相比现状有三处结构性变化，无法靠调整现有行类型实现：

1. **页面内出现分组标题**（「启动与操作」「截图行为」「主题」「界面缩放」「文件」「预览」…）：
   现有行模型是扁平列表，没有「分组」概念，所有行等权排列。9 个页面里 6 个需要分组标题。
2. **枚举型选项改为卡片或分段按钮**：外观页的主题三选在原设计里是三张带缩略预览的卡片，
   界面缩放是「自动 / 100% / … / 200%」一排等分按钮。现有的 `Radio` 行（左侧文字 + 右侧小圆点）
   表达不了这两种形态。
3. **窗口宽高比与留白**：设计稿的分组间距、卡片留白明显大于现有的紧凑行高。

ADR 0068 刚把通用页 / 外观页改成多列网格，其「不新增分组标题」的结论被本 ADR 取代。

## 决策

### 1. 分组标题成为独立行类型（`RowKind::GroupTitle`）

- 新增 `RowKind::GroupTitle`，高度 `GROUP_TITLE_H` = 28（1× 逻辑像素，使用时乘 `scale`）。
- **纯展示行，不参与命中**：`rect` 横跨内容区（用于绘制定位），但 `control` 与 `hover`
  都置为零尺寸。`interact::hit_line` 对它显式 `return None`——否则它会变成一个
  横贯内容区的隐形点击死角，挡住鼠标下方保证可点的元素。
- 对应的 `RowId::TitleTheme` / `TitleScale` 等只是标识，点击分发里没有分支。

### 2. 分段控件是「一排多个独立行」（`RowKind::Segments`）

- 每段是一个独立 `Row`，各自负责命中与胶囊绘制，走与开关 / 单选同一条命中路径。
- 整排的「浅底 + 外框」需要一次性画，于是**在布局阶段**把同一 `y` 上连续的段首尾拼成外框，
  存进 `Layout::segment_bars`（与既有的 `Layout::tab_bar` 同构）。
- 不在绘制时临时归组：悬停会触发重绘，那等于给热路径加一次无谓遍历
  （初版用 `BTreeMap` 每次重建，审查指出后移到布局阶段）。
- 合并规则必须检查「上一项也是同一 `y` 的段」：只比对 `bars.last().y` 会在
  「同 `y` 但中间夹了普通行」时错误合并，拼出一条横跨中间内容的浅底条。

### 3. 主题卡片：缩略预览 + 选中描边

- 三张卡片等分内容区，卡片体高度 `THEME_CARD_H` = 116，下方文字占 `THEME_CARD_CAPTION_H` = 30
  （含文字与它到卡片的间隙）。
- 「跟随系统」画成左上浅色、右下深色，中间一道斜切（上缘切点 60% 宽、下缘 32% 宽，
  越往下越靠左）。斜切用来同时表达「亮色」与「暗色」两种可能。
- **斜切必须用遮罩裁剪实现，不能逐列 `fill_rect`**：逐列填充出的竖条是方角，
  会盖掉卡片自身的圆角。实测表现是「上圆下方」，用户直接反馈过。
- 选中描边 2px（`stroke_rounded`），悬停 1px 次级色，常态 1px 分隔色。

### 4. 绘制模块按职责拆分

`draw.rs` 一度涨到 327 / 309 行（上限 300），按职责拆为：

| 文件 | 职责 |
| --- | --- |
| `draw.rs` | 整体构图：背景、页签容器、分段容器、按项派发、导航项、节标题、分隔线、浮层顺序 |
| `row_draw.rs` | 单行绘制：`RowKind` 分派、分段归组、开关动态文案、关于行、右对齐文本、`draw_text` |
| `page_controls.rs` | 分组标题、分段按钮与整排容器 |
| `theme_card.rs` | 主题预览卡片（含斜切）与卡片内占位内容 |
| `shape.rs` | 绘制原语：圆角路径、可变线宽描边、遮罩裁剪填充 |
| `controls/segment.rs` | 布局阶段的 `segment_bars` 计算 |

### 5. tiny-skia 遮罩的两条硬约束（踩过的坑）

- **Mask 必须与 `Pixmap` 同尺寸、无偏移**。`fill_path` 会按目标 tile 的屏幕坐标去
  `mask.submask(...)` 取区域，局部大小的 Mask 永远取不到；`apply_mask` 的文档也写明
  「No transform or offset are allowed」。曾试图按卡片包围盒分配小 Mask 省内存，
  结果遮罩全在画布外、深色整个消失。
- **不做跨调用的全局 Mask 缓存**。初版用过 `OnceLock<Mutex<Option<Mask>>>` 复用，
  代价是持锁跨越整段光栅化，且 panic 后 `into_inner()` 会拿到半写状态、
  渲染污染持续到进程重启。面板重绘由交互驱动（悬停 / 点击），不是每帧 60 次，
  一次全画布分配对分配器几乎无感——**现分配**才是这个场景的正确选择。

### 6. 分段按钮的文案用短标签

分段控件是六段平分内容区宽，`UiScale::title()` 给的「界面缩放·100%」根本放不下。
新增 `Scale100Short` … `Scale200Short` 四语短标签键（纯「100%」），
「自动」复用既有的 `ScaleAutoValue`。不写 `if lang`，与 ADR 0047 一致。

## 影响

- `src/settings/panel/controls/rows.rs`：`RowKind` 加 `GroupTitle` / `Segments`；
  `Layout` 加 `segment_bars`。
- `src/settings/panel/controls.rs`：`GROUP_TITLE_H`、`SEGMENT_H`、`THEME_CARD_H`、
  `THEME_CARD_CAPTION_H` 四个常量；`RowId::TitleTheme` / `TitleScale`；声明 `mod segment`。
- `src/settings/panel/controls/grid_pages.rs`：外观页从网格改为分组标题 + 卡片 + 分段；
  `mk_segment` 提升为 `pub(super)`。
- `src/settings/panel/controls/layout.rs`：`layout_full` 填充 `segment_bars`。
- `src/settings/panel/interact/mod.rs`：命中时跳过 `GroupTitle`。
- 新增 `row_draw.rs` / `page_controls.rs` / `theme_card.rs` / `shape.rs` / `controls/segment.rs`。
- i18n 四语新增 `ThemeGroupTitle` / `ScaleGroupTitle` / `Scale100Short` … `Scale200Short`。
- 测试：分组标题几何纳入 `rows_fit_inside_window_at_any_scale`；新增分段外框合并、
  主题卡片映射、卡片文字高度等用例。
- ADR 0068 §3「外观页不新增分组标题」被本 ADR 取代，§1 的窗口宽度结论仍有效。

## 未覆盖

- 本 ADR 只落地外观页。其余 8 页（通用 / 工具栏 / 快捷键 / 保存 / 预设水印 / 关于）
  的分组标题与版式改造在后续逐一进行。
- 视觉稿里「跟随系统」卡片内第二根灰横条被斜切截断的位置与设计稿有约 10% 的偏差，
  属可接受近似。

## 补充：通用页落地（UI 重设计）

- 设计稿 `1-通用.png` 里通用页不再是 ADR 0068 的多列网格，而是**单列整行 + 分组卡片**：
  「启动与操作」（开机自启 / 连按两次 Esc / 语言）与「截图行为」（窗口吸附 / 控件级捕捉 /
  屏幕吸色与放大镜 / 首屏快捷键提示 / 双击选区空白 / 贴图位置）各一张圆角卡片，
  底部一张卡片放长截图日志与配置文件位置。
- 卡片内行高 `LIST_ROW_H = 38`（设计稿行高），卡片水平内边距 `LIST_PAD = 16`。
  两分组 + 底部卡片合计 536 逻辑像素，落在固定 552 窗口高内（余 16）；
  沿用 46 的 `ROW_H` 会到 624，超出 552 窗口。
- 卡片几何不另算：`card::list_cards` 把**竖向相邻（下一行顶 = 上一行底）且同宽**的行
  归成一张卡片，分组标题打断归组；行自己的 `rect` 就是卡片范围（行宽 = 内容区宽）。
  卡片内相邻行之间生成一条分隔线存 `Layout::dividers`（行间 1px 浅线，用 `p.divider`）。
- 设计稿没有「配置文件位置」行（ADR 0067）：保留为底部卡片第二行（宽行，路径撑到卡片右缘），
  不删既有功能。
- `grid` 模块的多列网格排布（`Grid` / `grid_rows` / `grid_columns`）随通用页改版删除，
  只剩 `content_span` 移到 `layout`；`mk_cell` 与工具栏页的列数计算不动。
- `controls/grid_pages.rs` 只剩外观页布局，更名为 `controls/appearance_page.rs`；
  通用页的行几何在 `controls/list_page.rs`。

## 补充：工具栏页落地（UI 重设计）

- 设计稿 `2-工具栏.png`：顶部预览条（左侧「预览」、右侧当前可见项的迷你图标）+ 五组
  「组头复选框在左 + 图标按钮网格（上图下文、方形、整枚可点）」，页脚提示常显。
- 新增 `RowKind::ToolbarPreview`（纯展示，命中直接返回 `None`）；工具栏元素行仍为
  `RowKind::Toggle`（点击分发不变），绘制由 `toolbar_page::draw_slot` 特判。
  可见 = 强调色描边 + 正文色，隐藏 = 常规描边 + 次要色。
- 新常量 `TOOLBAR_PREVIEW_H=40` / `TOOLBAR_BTN_H=48` / `TOOLBAR_BTN_GAP=8` /
  `TOOLBAR_GROUP_GAP=4`；列数按量宽自适应，上限 `ToolbarGroup::MAX_COLUMNS` 5 → 6。
- 删除多列开关格遗留：`mk_cell` / `cell_label_w` / `CELL_PAD` / `CELL_GAP`。
- 页脚提示改为常显，文案改为「隐藏复制、保存按钮后，Enter 仍可复制，Ctrl+S 仍可保存」
  （四语同步）。
- 新增 `toolbar_glyph` 模块（元素图标与色块绘制），`toolbar_page` 保持 ≤300 行；
  `overlay::toolbar::tool_icon` 改为 `pub(crate)` 供设置面板复用。
- 新增 `Palette::card`（浅色纯白 / 深色比 `bg` 略亮）：图标按钮与预览条常态就有卡片底色，
  悬停再叠一层 `accent_soft`（设计稿不是只能悬停才显底色）。
