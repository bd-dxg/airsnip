// SPDX-License-Identifier: GPL-3.0-only
//! 控件模型（M3 / OUT-2 / issue #313）：行类型、布局项、单行几何与整页布局。
//! 从 `controls` 拆出，避免控件模型定义把父文件撑过单文件 300 行上限。

use crate::overlay::geometry::SelRect;

use super::{RowId, Section, Tab};

/// 行控件类型。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowKind {
    /// 开关（整行可点）。
    Toggle,
    /// 组头：组名 + 紧跟组名的三态勾选框（整组全显 / 全隐，EDT-16）。
    Group,
    /// 热键捕获按钮（点右侧区域进入捕获）。
    KeyCap,
    /// 单选（整行可点）。
    Radio,
    /// 只读：左侧标签 + 右侧说明文本。
    Readonly,
    /// 关于块：左侧产品名、右侧版本与许可。
    About,
    /// 外部链接：右侧强调色文字，点击用浏览器打开。
    Link,
    /// 状态行：右侧按钮（文案随状态变，忙时置灰），整行可点。
    Button,
    /// 支持项目块：高行（左侧文案 + 右侧赞赏码）。
    Qr,
    /// 文本输入框（OUT-2 / ADR 0041：「保存」页的路径模板）。
    TextInput,
    /// 下拉选择（OUT-2 / ADR 0041）：点开一层真列表（`Panel::open_select`），点选项生效。
    Select,
    /// 滑杆（issue #313）：右侧控件区内可点击 / 拖动调值（水印底色不透明度 0–100%）。
    Slider,
    /// 分组小标题（UI 重设计）：只画一行小字，不可点、不参与命中。
    GroupTitle,
    /// 工具栏页顶部「预览」条（UI 重设计）：纯展示，不可点、不参与命中。
    ToolbarPreview,
    /// 分段选择（UI 重设计）：一排等分按钮，选中项实底胶囊（界面缩放 6 项）。
    Segments,
}

/// 布局项：导航项、快捷键页的子页签、或内容行。
#[derive(Debug)]
pub enum Item {
    Nav(Section),
    /// 快捷键页的子页签（ADR 0041）：点它切换当前组的键帽行。
    Tab(Tab),
    Row(Row),
}

/// 单行控件几何与标识。
#[derive(Debug)]
pub struct Row {
    pub id: RowId,
    pub kind: RowKind,
    pub label: &'static str,
    /// 标签左内边距（含 DPI 缩放）：整行为 `PAD`，两列单元格较小。
    pub label_pad: i32,
    /// 悬停高亮矩形：内容区四周外扩 `HOVER_PAD`（含圆角绘制），保证高亮有内边距。
    pub hover: SelRect,
    /// 整行矩形（命中区）。
    pub rect: SelRect,
    /// 右侧控件区（开关/按键框/说明文本）。
    pub control: SelRect,
    /// 行内清除按钮（SYS-2，仅 `KeyCap` 行有意义；其余行为空矩形）。
    /// 与 `control` 分开命中：点键帽进捕获态，点这里是直接清空。
    pub clear: SelRect,
}

/// 面板内容布局：导航项 + 当前分类的行 + 总高度。
#[derive(Debug)]
pub struct Layout {
    pub items: Vec<Item>,
    pub height: i32,
    /// 分段控件的整排外框（UI 重设计：外观页的界面缩放）：每条对应一排段，
    /// 与 `tab_bar` 同构——布局阶段算好，「谁属于哪一排」不再由绘制时临时归组。
    pub segment_bars: Vec<SelRect>,
    /// 内容卡片（UI 重设计）：整块内容的浅底圆角容器，在行之前画。
    /// 快捷键页的键帽区就用它（设计稿：键帽包在一张白卡片里）；
    /// 通用页的每个分组一张卡（`card::list_cards`）。
    pub cards: Vec<SelRect>,
    /// 卡片内的行间分隔线（UI 重设计：通用页卡片里的相邻行之间画一条浅线），
    /// 与 `cards` 同源，布局阶段算好。其它页为空。
    pub dividers: Vec<SelRect>,
    /// 当前页子页签的整条分段控件外框（`None` = 当前页没有页签；快捷键页与保存页都有）。
    /// 绘制时先画这层容器，再画各项。
    pub tab_bar: Option<SelRect>,
}
