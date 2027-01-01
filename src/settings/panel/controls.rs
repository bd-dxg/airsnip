// SPDX-License-Identifier: GPL-3.0-only
//! 设置面板控件模型与布局（M3）：左侧分类导航 + 右侧内容区。
//! 本文件放常量、分类 `Section`、行 ID `RowId` 与子模块汇总；
//! 行 / 布局项模型在 `rows`，子页签与分段控件几何在 `tabs`，各页布局在 `sections` / `layout`。

use crate::i18n::SettingsKey as K;
use crate::settings::{ToolbarGroup, ToolbarSlot};

mod appearance_page;
mod card;
#[cfg(test)]
mod controls_tests;
#[cfg(test)]
mod general_tests;
#[cfg(test)]
mod hotkey_tests;
mod keyrows;
mod keys;
mod layout;
mod list_page;
mod rows;
mod scale;
#[cfg(test)]
mod section_tests;
mod sections;
mod segment;
mod tabs;
mod toolbar_layout;
use appearance_page::*;
pub use keyrows::*;
pub use keys::*;
pub use layout::*;
use list_page::*;
pub use rows::*;
pub use scale::*;
pub use tabs::*;

/// 窗口内容总宽（横向桌面窗口，宽高比约 1.52，issue #325）。
pub const W: i32 = 840;
/// 窗口内容总高：固定值，避免切换分类时窗口上下跳动。
/// 最高的分类是「关于」：内容高 516（含微信赞赏码块 200）+ 底部退款提示条 24
/// （`footer`，仅关于页绘制）+ 底部内边距 8，故取 552。
/// 提示条出现前是 520（各页最高为「工具栏」的 482），关于页那时只剩 4px 余量。
pub const H: i32 = 552;
/// 关于页底部退款提示条的高度（含上方分隔线）；窗口底部另留 8px 内边距。
pub const FOOTER_H: i32 = 24;
/// 左侧导航栏宽。
pub const NAV_W: i32 = 124;
/// 左右边距。
pub const PAD: i32 = 24;
/// 导航项高度。
pub const NAV_H: i32 = 44;
/// 右侧内容区顶部节标题高度。
pub const CONTENT_HEADER_H: i32 = 40;
/// 内容行高度。
pub const ROW_H: i32 = 46;
/// 整行右侧控件区的宽度（标准行与单列卡片行共用）；标签区不越过它。
pub const CONTROL_W: i32 = 260;
/// 单列卡片页（通用页，UI 重设计）的行高：设计稿是 38，比多列网格的 `ROW_H` 矮，
/// 两组卡片 + 底部卡片才装得进固定的 552 窗口高。
pub const LIST_ROW_H: i32 = 38;
/// 单列卡片页的水平内边距：卡片内标签左、控件右到卡片边缘的留白（设计稿约 15～16）。
pub const LIST_PAD: i32 = 16;
/// 单列卡片页的分组间距：卡片底到下一分组标题顶。
pub const LIST_GROUP_GAP: i32 = 12;
/// 单列卡片页的卡片间距：同组卡片底到下一张卡片顶（如截图行为卡片与底部日志卡片）。
pub const LIST_CARD_GAP: i32 = 10;
/// 两列排布时的列间距（快捷键页与「工具栏」页，见 `layout`）。
pub const GRID_GAP: i32 = 8;
/// 单元格内容的水平内边距（多列排布：单元格比整行窄，内边距略小）。
pub const CELLPAD: i32 = 16;
/// 悬停高亮矩形相对内容外扩的距离（让高亮四周留出余量，不再紧贴控件）。
pub const HOVER_PAD: i32 = 8;
/// 支持项目行高度（文案 + 赞赏码，高于标准行）。
pub const QR_ROW_H: i32 = 200;
/// 「工具栏」页的组头行高度（比标准行矮，五组标题不占太多竖向空间）。
/// ADR 0036 从 26 收到 24：工具组多了一个「移动」按钮（ 11 个 / 5 列 = 3 行），
/// 页脚提示与最后一排开关之间的呼吸空间只剩 2px，靠这 10px 补回。
pub const GROUP_H: i32 = 24;
/// 「工具栏」页单元格的水平内边距（多列布局，比整行小）。
pub const CELL_PAD: i32 = 6;
/// 多列单元格内标签与控件（开关 / 单选圈）的间距（issue #325 反馈）：控件紧跟标签右侧，
/// 不再贴到格子右缘——加宽后格子变宽，贴右缘会让控件离右邻标签更近、分不清归属。
pub const CELL_GAP: i32 = 10;
/// 开关胶囊宽度（绘制与命中共用，避免两处各写一份）。
pub const TOGGLE_W: i32 = 36;
/// 快捷键行右侧清除按钮边长（与键帽同高，视觉上齐平）。
pub const CLEAR_BTN: i32 = 30;
/// 键帽与清除按钮之间的间隔。
pub const CLEAR_GAP: i32 = 8;
/// 快捷键单元格高度（ADR 0041 回归「标签左、键帽右」并排后与标准行同高）。
pub const KEY_ROW_H: i32 = 46;
/// 键帽框宽度：能装下 `Shift+F1` 与「按下新键…」即可（右侧固定宽，标签区才稳定）。
pub const KEYCAP_W: i32 = 100;
/// 键帽框高度（与清除按钮同高，视觉上齐平）。
pub const KEYCAP_H: i32 = 30;
/// 路径模板输入框的高度（OUT-2 / ADR 0041）：比行矮，留出上下呼吸空间。
pub const INPUT_H: i32 = 34;
/// 快捷键页子页签行的高度（ADR 0041）。
pub const TAB_H: i32 = 32;
/// 分组小标题行高度（UI 重设计）：比标准行矮，只装一行 13px 小字。
/// 下列四个常量与 `ROW_H` / `TAB_H` 同口径：**均为 1× 下的逻辑像素**，
/// 实际使用时统一乘 `scale`。
pub const GROUP_TITLE_H: i32 = 28;
/// 分段选择行高度（UI 重设计：界面缩放的 6 段按钮）。
pub const SEGMENT_H: i32 = 40;
/// 主题卡片**卡片体**高度（不含下方文字标签，见 `THEME_CARD_CAPTION_H`）。
pub const THEME_CARD_H: i32 = 116;
/// 主题卡片下方文字标签占的高度：含文字本身与它到卡片的间隙
/// （间隙由 `draw_theme_card` 里的 `7 * s` 消耗，剩余给 14px 字）。
pub const THEME_CARD_CAPTION_H: i32 = 30;
/// 子页签左右内边距（文字之外）。
pub const TAB_PAD: i32 = 16;
/// 分段控件内选中胶囊相对单元格的内缩：有内缩 + 外框才看得出「这是一排可点的按钮」。
pub const TAB_INSET: i32 = 3;

/// 分类页。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    General,
    /// 工具栏可见性（EDT-16，issue #143）：逐元素显隐 + 组头全显 / 全隐。
    Toolbar,
    Hotkeys,
    Save,
    Appearance,
    About,
}

impl Section {
    pub const ALL: [Section; 6] = [
        Section::General,
        Section::Toolbar,
        Section::Hotkeys,
        Section::Save,
        Section::Appearance,
        Section::About,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::General => K::NavGeneral.text(),
            Section::Toolbar => K::NavToolbar.text(),
            Section::Hotkeys => K::NavHotkeys.text(),
            Section::Save => K::NavSave.text(),
            Section::Appearance => K::NavAppearance.text(),
            Section::About => K::NavAbout.text(),
        }
    }
}

/// 控件 ID。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowId {
    /// 开机自启开关。
    Autostart,
    /// 连按两次退出开关（OUT-3，issue #120）：有未保存标注时，同一键连按两次才退出。
    ConfirmCancel,
    /// 界面语言（I18N-1，issue #151 / ADR 0047）：通用页一行真下拉。
    Lang,
    /// 截图热键。
    HotkeyShot,
    /// 贴图热键。
    HotkeyPin,
    /// 再次截图键（覆盖层内按下，默认 Shift+F1，issue #118）：当前画面作为新底图重新框选。
    HotkeyRecapture,
    /// 保存（另存为对话框）键（OUT-2 / ADR 0041，默认 Ctrl+S）：覆盖层内带修饰键的组合键。
    HotkeySave,
    /// 快速保存键（OUT-2 / ADR 0041，默认 Alt+S）：按模板路径直接落盘。
    HotkeyQuickSave,
    /// 贴图边框切换热键（M2b，默认 Ctrl+F3）。
    HotkeyBorder,
    /// 长截图键（覆盖层内按下，默认 S）。
    HotkeyLongshot,
    /// 全屏键（覆盖层内按下，默认 F，ADR 0040）：光标所在显示器的整屏作为选区。
    HotkeyFullscreen,
    /// 上次区域键（覆盖层内按下，默认 R，ADR 0040）：复用上次框选区域。
    HotkeyLastArea,
    /// 工具切换键：移动选区（ADR 0036，框选完成后的缺省态；开 = 指针）。
    ToolMove,
    /// 工具切换键（M3）：矩形 / 箭头 / 文本 / 模糊 / 荧光笔 / 高亮。
    ToolRect,
    ToolArrow,
    ToolText,
    ToolBlur,
    ToolHighlight,
    ToolGlow,
    /// 工具切换键：序号标记（EDT-12）。
    ToolNumber,
    /// 工具切换键：直线（EDT-13）。
    ToolLine,
    /// 工具切换键：椭圆（EDT-14）。
    ToolEllipse,
    /// 工具切换键：手绘自由笔画（EDT-15）。
    ToolFreehand,
    ToolWatermark,
    /// 无修饰键风险提示（只读）。
    Widenote,
    /// 一键恢复默认快捷键（SYS-2，快捷键页底部）。
    ResetKeys,
    /// 贴图位置：屏幕中间（M2b）。开 = 居中，关 = 原位置。
    PinPosCenter,
    /// 双击选区空白的动作（ADR 0036）：开 = 贴到屏幕，关 = 复制截图。
    DoubleClick,
    /// 窗口吸附（CAP-6 / ADR 0037，issue #62）：默认开，关闭后行为与未实现本项时一致。
    WindowSnap,
    /// 控件级捕捉（CAP-6 二级 / ADR 0039）：在整窗吸附上再下钻到 UIA 子控件。
    ControlSnap,
    /// 首屏快捷键提示（ADR 0057，issue #271）：没有选区时在屏幕左侧列按键。
    KeyHints,
    /// 屏幕吸色（issue #281）：移动态光标旁显示取色浮层；关掉后不显示（`C` / `Shift` / 方向键微调一并失效）。
    ColorPicker,
    /// 打开日志文件夹（SYS-9 / ADR 0046）：长截图日志常开，用户只需把文件取出来；
    /// 按钮行为复用 `output::quick::open_folder`。
    OpenLogFolder,
    /// 配置文件位置（ADR 0067）：只读一行，展示当前实际路径（exe 同目录或回退的 %APPDATA%）。
    ConfigPath,
    /// 主题：跟随系统。
    ThemeFollow,
    /// 主题：浅色。
    ThemeLight,
    /// 主题：深色。
    ThemeDark,
    /// 界面缩放（CAP-5）：自动（按显示器 DPI + 分辨率）。
    UiScaleAuto,
    /// 界面缩放：固定 100%。
    UiScale100,
    /// 界面缩放：固定 125%。
    UiScale125,
    /// 界面缩放：固定 150%。
    UiScale150,
    /// 界面缩放：固定 175%。
    UiScale175,
    /// 界面缩放：固定 200%。
    UiScale200,
    /// 分组小标题·主题（外观页，UI 重设计）：纯展示，不参与命中。
    TitleTheme,
    /// 分组小标题·界面缩放（外观页，UI 重设计）：纯展示，不参与命中。
    TitleScale,
    /// 分组小标题·启动与操作（通用页，UI 重设计）：纯展示，不参与命中。
    TitleGeneralStartup,
    /// 分组小标题·截图行为（通用页，UI 重设计）：纯展示，不参与命中。
    TitleGeneralCapture,
    // 旧版只有一个「整条路径模板」输入框（`QuickTemplate`），ADR 0041 改成目录 + 文件名。
    /// 关于（版本与许可）。
    About,
    /// 官网（关于页，点击用浏览器打开）：唯一官方下载渠道 + 永久免费声明，
    /// 让拿到第三方打包版的用户能对照出官方版本。
    Homepage,
    /// 项目地址（关于页，点击用浏览器打开）。
    Repo,
    /// 第三方组件声明入口（M5，PRD §9）。
    Licenses,
    /// 检查更新（SYS-7）：右侧显示当前更新状态，整行可点。
    CheckUpdate,
    /// 我要反馈（SYS-8）：不单独占一行，作为「关于」行右侧的按钮；
    /// 点击后把版本 / Windows 版本 / 显示器 / HDR / 显卡写进剪贴板。
    CopyInfo,
    /// 启动时自动检查更新开关（SYS-7）。
    AutoCheckUpdate,
    /// 支持项目（关于页：文案 + 微信赞赏码）。
    Reward,
    /// 快速保存后显示通知（OUT-2 / ADR 0041，默认开）。
    SaveNotify,
    /// 快速保存同时复制到剪贴板（OUT-2 / ADR 0041，默认关）。
    SaveCopy,
    /// 保存目录（OUT-2 / ADR 0041）：只读一行，点击 = 用资源管理器选目录。
    QuickDir,
    /// 文件名模板（OUT-2 / ADR 0041）：自绘输入框（不含扩展名，可含变量）。
    QuickName,
    /// 保存格式下拉（PNG / JPEG / WebP）。
    QuickFormat,
    /// 同名策略下拉（自动加序号 / 覆盖）。
    QuickOnExist,
    /// 模板预览（只读）：渲染后的真实路径。**纯展示、不可点**（ADR 0041 修订：
    /// 曾经点它会弹资源管理器，误点代价大且不是用户预期）。
    QuickPreview,
    /// 打开模板目录。
    SaveOpenFolder,
    /// 变量说明（展开浮层，列出所有可用变量）。
    VarHelp,
    /// 自动水印预设（issue #313）：四角文本框。
    WaterTopLeft,
    WaterTopRight,
    WaterBottomLeft,
    WaterBottomRight,
    /// 水印字体（下拉，选项 = 现有字体列表）。
    WaterFont,
    /// 水印文字颜色（下拉，选项 = 快捷色板，色块+色名）。
    WaterColor,
    /// 水印黑底不透明度（0–100% 滑杆）。
    WaterBgAlpha,
    /// 占位符提示行（只读）。
    WaterHint,
    /// 工具栏元素显隐开关（EDT-16）：一个元素一行（多列排布）。
    Toolbar(ToolbarSlot),
    /// 工具栏组头（EDT-16）：整组全显 / 全隐，部分可见时半选。
    ToolbarGroup(ToolbarGroup),
}
