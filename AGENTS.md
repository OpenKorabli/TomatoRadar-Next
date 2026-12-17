# AGENTS.md

本文件约定在 `TomatoRadar`（番茄雷达）中新增或修改前端界面、桌面命令及多语言文案时需遵守的统一规范。

## 1. 样式与主题的单一事实来源

- **`src/app.css`**：定义深色（默认）与浅色（`:root[data-theme='light']`）两套主题 CSS 变量。组件内禁止硬编码与主题冲突的颜色值，统一复用 `--surface`、`--text`、`--text-secondary`、`--text-muted`、`--control-bg`、`--control-border`、`--border-subtle`、`--info`、`--warn-text`、`--danger-text`、`--focus-ring`、`--metro-accent` 等语义变量。
- **`src/lib/metro.css`**：定义全应用共享的 Windows 8 Modern（Metro）基础控件与文本规范类：
  - 交互控件：`.metro-button`、`.metro-choice`、`.metro-icon-button`、`.metro-link`、`.metro-select`、`.metro-input`、`.metro-checkbox`、`.metro-circle-back`（及修饰类 `.metro-compact`、`.metro-primary`、`.metro-danger`）。
  - 容器与遮罩：`.metro-panel`、`.metro-dialog`、`.metro-overlay`、`.metro-dialog-actions`。
  - 文本与标题：`.metro-dialog-title`、`.metro-group-title`、`.metro-body`、`.metro-help`、`.metro-label`。

## 2. 控件复用与样式统一规则

1. **优先复用 `.metro-*` 基类**：新增按钮、开关选项、下拉框、输入框、复选框或文字链接时，必须在模板中直接挂载对应的 `.metro-*` 类，避免在组件 `<style>` 中重复编写基础外观、悬停态、禁用态和焦点环。
2. **新增通用控件模式应上收**：当某个基础交互模式可能被多处复用（例如行内文本链接按钮 `.metro-link`）时，应将其定义放入 `src/lib/metro.css`，而不是仅留在单个 `*.svelte` 组件内。
3. **保持视觉与交互口径一致**：
   - 控件统一保持直角风格（`border-radius: 0`，圆形返回/应用栏图标按钮除外）。
   - 禁用态透明度统一为 `0.55`（复选框为 `0.45`）。
   - 键盘焦点环统一使用 `2px solid var(--focus-ring)`；向 `src/lib/metro.css` 新增可交互 `.metro-*` 类时，需同步检查是否应纳入 `:root:not([data-keyboard-nav]) :is(...):focus-visible` 规则，避免指针点击时出现多余外框。
4. **组件 `<style>` 的职责边界**：单个 `*.svelte` 文件中的 `<style>` 仅保留本组件特有的结构布局、间距、网格列宽与局部内容排版，不重写共享控件的底层视觉规则。

## 3. 面板、对话框与设置项行布局规则

- **抽屉面板（Flyout）**（如 `SettingsFlyout.svelte`、`AboutFlyout.svelte`）：
  - 外层使用 `.flyout-layer` + `.metro-overlay` + `.flyout.metro-panel`（常规宽度 `430px`，`max-width: 1000px` 断点下为 `390px`）。
  - 页头返回按钮使用 `.metro-circle-back`，分组标题使用 `.metro-group-title`。
- **模态对话框（Dialog）**（如 `CloseDialog.svelte`、`DirectoryDialog.svelte`、`OptInDialog.svelte`）：
  - 使用 `.metro-overlay` + `.metro-dialog`，标题使用 `.metro-dialog-title`，正文使用 `.metro-body`，底部操作区使用 `.metro-dialog-actions`。
- **设置项行布局**：
  - 单个开关或单个数值输入项（含标题与辅助说明）统一复用 `.line-setting`：左侧为 `.line-copy`（可嵌套 `<small>` 辅助说明），右侧为 `<Switch>` 或固定紧凑宽度的 `.metro-input`（数字输入框需启用 `font-variant-numeric: tabular-nums`）。
  - 不要为单个输入项随意编写独立的 `max-width` 容器，也不要跨分组借用语义无关的多列/阈值类（例如 `.stable-field`），以保证同面板右侧控件边缘对齐。
  - 成对出现的相关输入项或语言选择器应使用两列等宽网格（`grid-template-columns: minmax(0, 1fr) minmax(0, 1fr)`）。
- **可访问性与键盘焦点陷阱**：
  - 所有表单输入控件需通过 `<label for="...">` 与描述文本明确关联。
  - 存在可聚焦 `<input>` 的抽屉面板或模态对话框，其 `Tab` 焦点循环选择器必须包含 `input:not([disabled])`。

## 4. 配套约定（外链、多语言与验证）

- **外链访问安全**：前端触发外部网页跳转时，不得直接向后端传入任意 URL 或在 WebView 内跳转；必须在 Rust 侧通过固定枚举白名单命令组装并打开（如 `open_feedback_link`、`open_about_link`、`open_player_profile`）。
- **7 种语言同步覆盖**：任何用户可见文案必须在 `src/lib/messages.ts` 中同步提供全部 7 种语言（`zh-CN`、`zh-TW`、`en`、`ja`、`de`、`es`、`ru`），并遵守 `src/lib/i18n.test.mjs` 中的占位符与用语校验。
- **变更验证**：修改完成后应运行前端测试、类型检查与构建（`pnpm test`、`pnpm check`、`pnpm build`）以及 Rust 检查（`cargo fmt --all -- --check`、`cargo test --workspace --locked`、`cargo test --locked -p tomato-radar --no-default-features --features msix`、`cargo clippy --workspace --all-targets -- -D warnings`）。
