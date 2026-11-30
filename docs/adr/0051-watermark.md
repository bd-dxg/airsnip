# 51. 水印：第 11 种标注对象，本地坐标旋转 + 两段式栅格化

- 状态：已采纳（v1.0.0 之后）
- 影响范围：`src/editor/water.rs`（新，几何与常量）、`src/editor/mod.rs`（`Kind::Watermark` /
  `WaterContent` / `bounds`）、`src/editor/{hit,transform,tool}.rs`、
  `src/render/watermark.rs`（新，栅格化）、`src/render/image_asset.rs`（新，三种格式解码 + 缓存）、
  `src/render/{mod,icon/data}.rs`、`src/overlay/water.rs` / `water_edit.rs`（新）、
  `src/overlay/{opts,init,run,mod}.rs`、`src/overlay/interaction/draft.rs`、`src/overlay/wheel.rs`、
  `src/overlay/number_edit.rs`（双击分流）、`src/overlay/pick/mod.rs`、`src/overlay/objedit/{mod,drag,frame}.rs`、
  `src/overlay/cursor/mod.rs`、`src/overlay/toolbar/{mod,layout,draw,tip}.rs`、
  `src/overlay/annotation` 关联的 `annotate.rs` / `annotate/style.rs`、
  `src/settings/water.rs`（新，偏好 + 静态槽）、`src/settings/{mod,hotkey,toolbar}.rs`、
  `src/settings/panel/controls.rs`、`src/settings/panel/controls/keyrows/*`、
  `src/i18n/{key,zh_hans,zh_hant,en,ja}/*`、`src/app/{filedlg,actions,pin_edit,wndproc}.rs`、
  `assets/icons/ui/toolbar/watermark.svg`（新）、`Cargo.toml`（新增 `jpeg-decoder`）
- 相关：issue #233、ADR 0004（自绘文本）、ADR 0010（圆角手柄）、ADR 0023 / 0036（绘制 / 移动态）、
  ADR 0034（IME 候选框锚点）、ADR 0043（渐变不适用于水印）、ADR 0047（i18n）、
  ADR 0049 / 0050（文本输入与折行）

## 背景

issue #233：发出去的截图被转发到别处，事后无法看出泄漏来源。用户希望在 AirSnip 里直接加水印，
而不是先在别的工具里盖章再截图。

需求拆开是四件事：**文字水印 / 图片水印**、**透明度可调**、**单个或平铺**、**能改**（拖位置、缩放、
旋转、撤销、删除）。

## 决策

### 1. 水印是**标注对象**，不是导出期叠加层

新增 `Kind::Watermark`，进 `Document` 的对象列表。备选方案是「出图前统一盖章」——位置固定、
每张一样、用户看不见成品；对象方案的代价只是要补齐 `bounds` / `hit` / `transform` / 渲染分支，
换来选中、移动、八向缩放、方向键微调、`Del`、`Ctrl+Z` 全部免费继承，而且
`baked_selection` 是复制 / 保存 / 快速保存 / 贴图 / 长截图的**唯一出口**，
水印因此自动对所有输出生效，不需要给每条路径各写一次判断。

不新增「水印只进文件、不进剪贴板」这类开关：同一张画布上的东西必须一致，否则同一次操作
四个出口给出四种结果，用户没法预期。

### 2. 数据模型：本地对角点 + 绕中心角度 + 内容

```rust
Kind::Watermark { a, b, angle, alpha, tile, content: Arc<WaterContent> }
WaterContent::Text { text, font_family, bold, italic }   // 字号不存：由框高决定
WaterContent::Image { path }                              // 只存路径，像素按需解码
```

- `a` / `b` 是**未旋转**的本地对角点，`angle` 是绕框中心的顺时针弧度。
- `content` 用 `Arc` 包住：撤销栈是整份对象列表快照，文字 / 路径不随历史层数膨胀。
- 文字字号**不存**——框即尺寸：字号 = 框高 × `TEXT_BOX_RATIO`(0.8)，超宽再按比例缩到放得下。
  存字号会让「拖高框」与「字号」两个来源打架（ADR 0050 的 `wrap` 固化是同一类取舍）。
- 图片只记路径：用户换图 / 删图立刻反映，不用刷新配置；文件没了就静默不画，对象保留。

### 3. 旋转：命中、缩放、手柄全走**本地坐标**

用户明确要求「旋转后的框」，而不是「水平包围框 + 内容转」。所以：

- `Kind::bounds()` 返回**旋转后 AABB**（脏区与绘制裁剪用），
- 命中测试把鼠标点**逆旋转**回本地坐标，再按矩形内部判定（`editor::water::unrotate_about`），
- 八向手柄位置 = 本地位置绕中心旋转，缩放时把鼠标逆旋转回本地、按本地框算新框、
  再 `remap(local_from, local_to)`（`Kind::remap` 对水印只映射 `a` / `b`，角度不变），
- 旋转手柄在本地「顶边中点外推 `ROTATE_GRIP_BASE`(14px)」处（**不画引出线**：竖线看着像多了一根杆，
  靠缩短的间距表明归属），再随角度旋转；拖动时
  角度 = `atan2(鼠标 − 中心) + 90°`，`Shift` 吸附 15° 整数倍，
- `pick::hit_frame_edge`（选中对象框边 = 拖动移动）同样先逆旋转，否则旋转 45° 时
  鼠标会拖到一条看不见的斜边上。

**两个角度必须区分开**（用户反馈后的修订）：

| 函数 | 语义 | 平铺时 | 用在哪 |
| --- | --- | --- | --- |
| `water::frame_angle` | **框**的角度 | 恒 0（框是水平区域） | 命中、八向手柄、缩放、脏区、框边拖动 |
| 对象上的 `angle` | **内容**角度 | 阵列方向（默认 45°） | 单个水印的整层旋转；平铺的 tile 方向与旋转手柄位置 |

最初把 45° 同时施加到框上，结果是「拖出一个斜框、内容还转出框外」——用户实测反馈。

代价是这一批唯一一处改动通用代码的地方（`objedit` 的命中 / 拖动 / 绘制），其余九种对象
行为不变，靠 `Kind` 分支隔离。

### 4. 平铺：框是水平区域，tile 各自斜放（可调角度）

平铺 = 「防盗图底纹」：用户拖一个**区域**，里面按角度铺满内容。

- **框始终水平**（`frame_angle` 恒 0）：它是「铺哪一片」的区域框，不是斜放的矩形。
  把 45° 也施加到框上会让用户拖出斜框、手柄跟着转，且平铺根本不提供「旋转整个框」的语义。
- **tile 各自按内容角度斜放**，默认 45°（`default_angle`）；**旋转手柄照旧可用**，
  拖动它就改阵列方向（`Shift` 吸 15°），手柄位置随内容角度转、框不转。
- 行高 = 框高 / 4（`TILE_ROWS`）但不小于 `TILE_MIN_SIZE`(14px)：框很小时宁可少铺几行，
  否则字号只有几像素、糊成一团。间距 = 内容尺寸 × 1.6（`TILE_GAP`），奇数行错半格。
- 图片平铺的宽度按原图比例，文字平铺的字号同样按行高算。

**曾经的做法（已废弃）**：把整块图层旋转 45°。那样旋转后的内容会溢出框（实测框
`(100,100)-(300,220)` 的像素跑到 `(89,52)-(305,272)`），看起来像「铺满了整个截图区域」，
而且整层重采样让文字发虚。现在 tile 先在图层内各自摆好，全部落在框内（有单测守门）。

### 5. 渲染两段式：先在本地框图层里画，再旋转合成

直接在旋转坐标系里画会撞上裁剪问题：平铺阵列必须限制在框内，而 tiny-skia 的
`draw_pixmap` 没有 clip mask 参数，文字绘制路径（DirectWrite 栅格化）也不接受 mask。

做法：先建一张**本地框尺寸**的临时 `Pixmap`（天然裁在框内），在里面完成文字 / 图片、
单个 / 平铺的绘制，再 `draw_pixmap` 合成到主图：

- **单个**：内容水平画好，整层绕框中心旋转 `angle`，透明度走 `PixmapPaint::opacity`；
- **平铺**：整层**不旋转**，每个 tile 先画到一张小图，再按 `angle` 方向摆到阵列位置并各自旋转，
  全部落在图层（框）内——这是「不溢出框」的关键。

`PixmapPaint::quality` 必须显式给 `Bilinear`：默讠是 `Nearest`，斜放时文字 / 图片会起
严重锯齿（用户反馈的「像劣迹油墨」就是这个）。

临时图边长上限 4096px（超出等比降分辨率）：4K 全屏水印正好在限内，再大只是白烧内存。
导出烘焙复用同一个 `draw_object_with`，所以屏幕与文件逐像素一致。

**在这张透明图层上画字踩到一个既有 bug**（用户反馈「文字有一圈描边」）：
`render::text_bitmap::blend_glyphs` 把目标 alpha 写死 255——截图底图不透明时等价，
但图层是透明的，AA 边缘（覆盖度很小）于是变成「alpha 255 + RGB≈0」= **不透明近黑**，
叠上去就是每个字外围一圈黑边。改为预乘 source-over（`d[3] = a + d[3]·inv/255`）：
不透明底行为一字不变，透明底得到真实覆盖度。回归测试在 `text_bitmap::tests`
（透明底 RGB 必须与 alpha 同步）与 `render::watermark::text_watermark_has_no_dark_outline`。

### 6. 图片解码：三种格式各用现成解码器，结果统一预乘 RGBA

| 格式 | 解码器 | 说明 |
| --- | --- | --- |
| PNG | `png`（已有） | 与 `pin::clipboard` 同一套 `Transformations` |
| JPEG | `jpeg-decoder` 0.3（**新增**） | MIT/Apache-2.0，与 GPL-3.0 兼容；体积远小于 `image` |
| WebP | `image-webp`（已有） | 仅用到 decoder 侧 |

- 缓存 key = 路径 + 修改时间 + 文件字节数，任一变化即重新解码（用户换图要立刻生效）；
- 上限 4 项，超出整表清空（水印不会用到很多图，做 LRU 不值得）；
- 直通 RGBA → **预乘** RGBA（tiny-skia 内部是预乘，不换算会发白）；
- 灰度 / 灰度+alpha / 索引色都归一成 RGBA。

### 7. 工具栏：第一行一格，第二行给水印控件

- 第一行「手绘」与「移动」之间加一格（`ToolbarSlot::Tool(Watermark)`，稳定键 `tool.watermark`），
  可见性元素 24 → 25；
- 快捷键字母 **W**（数字 1-0 已被十个工具占满；`ToolKeys::watermark`，可改、参与冲突检测，
  键帽表 20 → 21 项）；
- 第二行改造成「按行型渲染」：`SecondRow::{None, Text, Water}`，文本工具给字体行，
  水印工具 / 选中水印给水印行（`[文字][图片] │ [单个][平铺] │ 40% [换图]`）；
  `bar_stale` 从比较 `bool` 变成比较 `SecondRow`（文本行 ⇄ 水印行也要重建布局）；
- 图片模式还没选过图时，切到水印工具**立即弹文件对话框**；取消则退回文字模式
  （否则会停在一个永远画不出来的状态）。

按钮宽度 38 基准像素是为语言留的：英文 `Image` / `Single` 与日文 `タイル` 都要放得下，
译句刻意用短词（`WaterPickImage = "Pick"`），不是文风问题。

### 8. 交互细节

- **拖框松手就进文字输入**：内容为空时 `commit_draft` 立刻 `begin_water_text`；
  已有上次文字则直接落（沿用记忆，双击再改）。
- **只点一下不拖**：给一个「选区宽 1/4」的默认框（`water::default_box`），不按误触丢弃——
  水印之后还要打字 / 选图，点一下就有比「点歪了没反应」友好。
  `is_degenerate` 对水印恒 `false`，避免被误触逻辑清掉。
- **滚轮 = 透明度**（选中水印时），每格 5%，范围 5%–100%，默认 40%，`Ctrl` 三倍步进；
  同时写回运行时默认值，下次绘制沿用。水印没有「字号可调」这回事（框即尺寸），
  所以不与文本 / 徽标的滚轮语义冲突。
- **双击分流**：文字水印 → 改文字；图片水印 → 换图（与第二行「换图…」同一条路径）。
- **文字空内容 = 删除该水印**（与文本对象同语义）。
- 颜色：文字跟当前色块，图片保持原色（只受透明度影响）——保留 logo 本来颜色，
  避免「统一单色」把品牌图弄成一张褪色块。

### 9. 配置：只做运行时记忆，不新增设置页

设置面板已无竖向余量（关于页 552 高只剩 4px，加一行就得减一行）。这些值都属于
「上次怎么用就怎么用」的操作记忆，与色块 / 线型 / 字号同一套语义：

`[water] kind / text / image / alpha / tile`，覆盖层线程结束时写入静态槽
（`settings::water::water_store`），主线程在 `WM_OVERLAY_DONE` 取出写回配置并保存。

`sanitized()` 在加载时夹紧：透明度夹到 5%–100%（手改配置写 0 会让水印消失、写 3 会盖死底图），
图片模式但没有路径时退回文字模式。`WaterKind` 的 serde 是**手写**的——未知值必须回落而不是
报错，否则 `Config::load` 的 `unwrap_or_default()` 会把用户全部设置一起重置（ADR 0047 踩过）。

### 10. i18n

新增键：`SettingsKey::ToolWatermark`（工具名 / 工具栏页标签 / 键帽行标签）、
`OverlayKey::{TipToolWatermark, WaterText, WaterImage, WaterSingle, WaterTile, WaterPickImage, TipWaterOpacity}`、
`AppKey::DialogPickImage`。四门语言齐全，`check-i18n.ps1` 的 `$MIGRATED` 加上
`src/render/{watermark,image_asset}.rs`、`src/editor/water.rs`、`src/overlay/{water,water_edit}.rs`。

## 已知边界

- **旋转只给水印**。其他九种对象不引入 `angle`，避免把旋转 / 命中 / 导出一次性铺开到全部类型。
- **平铺的框不平铺移/旋**：框是水平区域，只能缩放；调角度改的是 tile 方向，不是框。
  想把「斜框区域」也做出来，得引入第二个角度语义，本批不做。
- **旋转水印的文字输入框不旋转**：编辑时输入框按未旋转的框摆放（文字本身仍是水平输入），
  旋转角度较大时位置会与最终效果略有偏差，提交后即按旋转绘制。
- 行尾空格 / 折行由 DirectWrite 决定（ADR 0050 同一套边界）；水印文字**不折行**，超宽缩小字号。
- 图片解码失败（损坏 / 不支持的子格式）静默不画，不弹框；目前没有「图片无效」提示。
- 临时图上限 4096px：更大的水印框会降低栅格分辨率（看起来略糊），不会失败。
- `cargo deny check` 的 advisories 仍报既有 `curve25519-dalek 4.1.3` 公告（与本功能无关）。

## 测试

- `editor::water`：旋转后 AABB、逆旋转还原、15° 吸附、图片保比例、默认框夹回选区、平铺尺寸。
- `render::watermark`：图片缺失时不动底图、退化框 / 0 透明度早退、等比贴合。
- `render::image_asset`：预乘换算、RGB / 灰度补 alpha、缺失文件返回 `None`。
- `settings::water`：透明度夹紧 + 无图退回文字、未知类型不报错、静态槽存取。
- `overlay::water`：图片模式无路径时不产出内容、换内容只在拿到水印对象时生效。
- `overlay::water_edit`：输入框居中位置与渲染侧同一算式。
- `overlay::objedit`：旋转手柄命中、旋转框四角与手柄位置。
- 既有守门测试同步更新：`Tool::ALL` 长度、第一行元素数 23 → 24、第二行 actions 29 → 30、
  键帽表 20 → 21、`bar_stale` 用 `SecondRow`。
