# ADR 0063：贴图二次编辑操作提示（issue #302）

## 状态

已采纳。

## 背景

issue #302：贴图二次编辑（ADR 0028）工具栏上只看到「复制 / 保存」，点了以后编辑窗口关闭、
贴图恢复成编辑之前的样子。用户不知道**把修改写回贴图**的入口是 `Enter` / 空格 / 选区空白双击，
只能绕路「复制 → 从剪贴板贴图」。ADR 0028 把完成动作放在这几个键上，但编辑界面没有任何提示。

首屏快捷键提示（ADR 0057）只在普通截图无选区时出现，且 `hints_visible` 排除 `locked_selection`，
贴图编辑模式下完全没有提示。

## 决策

### 1. 复用同一块提示面板与 `key_hints` 开关

- `[ui] key_hints`（默认开）继续控制全部快捷键提示，不新增设置项与配置字段；关闭后贴图编辑也不显示。
- 面板样式、字号、绘制、鼠标压上隐藏全部复用 `src/overlay/hints/`，只按 `locked_selection` 分两套行表与落点。

### 2. 行表三条

```
Enter / 空格 / 双击   保存到贴图
Ctrl+Z                 撤销
Esc                    取消编辑
```

- 只解决「怎么保存 / 怎么退出」两件事；裁剪、工具栏按钮、撤销在工具栏上已有入口。
- 保存行的键名整句进语言表（含「空格」「双击」这类非按键文字），与首屏「滚轮」同一口径。
- 说明里的「撤销」复用既有 `TipUndo` 文案。

### 3. 显示时机：整个编辑过程一直显示

贴图编辑模式选区锁定、没有「框选阶段」，与首屏的「开始框选就隐藏」不同：
进入编辑就出现，一直留到退出编辑；鼠标压上去整块隐藏、移开回来（ADR 0057 修订的同款交互），
仅拖拽 / 文本输入中不画（与首屏判据一致）。

### 4. 位置：贴图内容左下角，钳回编辑窗口

编辑窗口只包住「贴图 + 工具栏」（ADR 0028），窗口左下角会被工具栏占据：
贴图比工具栏窄时，直接复用窗口左下角会盖住工具栏按钮。

- 锚在贴图内容矩形（`selection`）左下角；
- 面板比贴图宽时借内容两侧的窗口余量向右铺，仍放不下则左移贴住窗口左缘；
- 纵向钳在窗口内，保证完整可见。
- 绘制仍在 `draw_floaters` 最上层、不进导出烘焙；整块进 `expand_for_chrome`（既有路径）。

### 5. 编辑模式下双击恒为完成

`on_lbutton_dblclick` 双击选区空白原本按 `double_click` 设置分流（复制 / 贴图），
贴图编辑模式（`locked_selection`）下若设置成「贴到屏幕」会走 `on_pin()` 新建一张贴图，
而不是按 ADR 0028 写回当前贴图。改为 `locked_selection` 时恒走 `finish_output()`，
与提示文案「双击 = 保存到贴图」一致。

## 影响

- `src/overlay/hints/{mod,draw}.rs`：`hints_visible` / `hints_rows` / `panel_rect` 增加 `locked_selection` 分支；
  新增 `place_panel_in`、`pin_edit_rows`。
- `src/i18n` 新增 3 条键（`HintPinSaveKey` / `HintPinSave` / `HintPinCancel`），四门语言齐全。
- `src/overlay/interaction/mouse/up.rs`：编辑模式双击恒完成。
- 提示宽度测试 `panel_fits_screen_in_every_language` 一并量贴图编辑行。
