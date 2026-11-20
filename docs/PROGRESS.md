# Telluma 开发进度与交接文档

> 本文档记录从 Phase 0 至今的每一步开发进度、已确认的产品/交互决策、当前代码架构以及后续 Phase 5–6 计划。新开对话可直接阅读 [AGENTS.md](../AGENTS.md)、[CLAUDE.md](../CLAUDE.md) 与本文档无缝接续开发。

---

## 1. 阶段进度总览

| 阶段 | 内容摘要 | 状态 | Commit |
| --- | --- | --- | --- |
| **Phase 0** | 工程搭建、GPUI 依赖锁定、模块骨架 | ✅ 完成 | `63dc478` |
| **Phase 1** | 纯逻辑内核（`model/` + `engine/` + `theme/` + 完整单元测试） | ✅ 完成 | `63dc478` |
| **Phase 2** | 统一 Retina 画布渲染引擎（CoreGraphics/CoreText）+ 完整播放模式 | ✅ 完成 | `63dc478` |
| **Phase 3** | 画布编辑交互（选择、缩放、吸附对齐、连线、左侧工具条、浮动工具栏、右键菜单） | ✅ 完成 | `2fda79f` |
| **Phase 4** | 无框实时 Markdown 编辑、可收起「播放顺序」面板、播放与编辑体验打磨 | ✅ 完成 | `cdd8e93` |
| **Phase 5** | `.telluma` 文件包读写与自动保存、真实图片渲染与导入、欢迎/设置窗口、菜单栏与署名 | ⏳ 下一步 | — |
| **Phase 6** | macOS 原生平台层（系统强调色监听、最大 16:9 窗口、播放自动隐藏鼠标） | ⏳ 待开始 | — |

- **当前分支**：`main`（最新代码 commit `cdd8e93`，领先 `origin/main` 2 个本地 commit；除非用户明确要求，不要自动 `git push`）。
- **验证基线**：`cargo build && cargo test --lib` 保持 **0 warnings，49/49 单元测试全绿**。

---

## 2. 已完成阶段详解

### Phase 0–2：内核、统一 Retina 渲染器与播放模式（`63dc478`）
- **数据模型与示例画布**：[src/model/](../src/model/)（`types.rs`、`board.rs`、`sample.rs`），完整覆盖 4 种卡片（`Text` / `Image` / `Code` / `Sticky`）、3 种自由元素（`Label` / `Frame` / `Shape`）、有向连线、播放步骤 `steps`、JSON 版本校验与内置 9 卡片示例画布。
- **纯逻辑引擎（零 GPUI 依赖）**：
  - [src/engine/camera.rs](../src/engine/camera.rs)：对数缩放插值、自适应飞镜时长、点阵网格密度与淡出计算；
  - [src/engine/geometry.rs](../src/engine/geometry.rs)：障碍感知自动连线出入口、三次贝塞尔路径采样、弧长裁剪、箭头与标签胶囊定位；
  - [src/engine/highlight.rs](../src/engine/highlight.rs)：基于 Tree-sitter 的 6 种语言代码高亮（Python / TypeScript / JavaScript / Rust / Shell / JSON）与行内 Markdown 解析；
  - [src/engine/history.rs](../src/engine/history.rs) & [src/engine/ops.rs](../src/engine/ops.rs)：快照撤销栈（上限 50）、事务合批 `begin_edit`/`finish_edit`，所有文档变更统一经由 `BoardStore`；
  - [src/engine/player.rs](../src/engine/player.rs)：播放状态机（单步前进/后退、全景 `O`、长按 `F` 透视、点击已揭示卡片窥视、`Home`/`End`/`Esc`）。
- **统一 Retina 卡片渲染器**：[src/platform/mac.rs](../src/platform/mac.rs) + [src/ui/card_cache.rs](../src/ui/card_cache.rs) + [src/ui/node.rs](../src/ui/node.rs) + [src/ui/edge.rs](../src/ui/edge.rs)
  - 所有卡片与标签均按世界坐标 `s = 1.0` 用 macOS CoreText + CoreGraphics 一次性烘焙为 2x/4x Retina `RenderImage`（内容哈希缓存），GPU 按单一硬件过滤四边形 120 FPS 缩放，彻底消除双渲染器跳变与字形图集抖动。
- **播放动画与 HUD**：[src/ui/play_anim.rs](../src/ui/play_anim.rs) + [src/ui/play_hud.rs](../src/ui/play_hud.rs)，支持卡片上浮淡入、连线按弧长绘制、聚焦高亮环、底部自动隐藏播放 HUD、全屏切换与原生标题栏自动隐藏。

### Phase 3：画布编辑模式（`2fda79f`）
- **纯逻辑编辑状态机**：[src/engine/editor.rs](../src/engine/editor.rs)，覆盖命中测试（端口 → 缩放边角 → 前景自由元素 → 卡片 → 连线 → 分组框边框/标题）、有序多选（支持 `Shift` 加选与按点击顺序 `L` 链式连线）、8 方向缩放几何与最小/最大尺寸约束、6px 吸附对齐与 `#FF2D55` 辅助线（按 `⌘` 临时关闭）。
- **编辑态画布与悬浮控件**：[src/ui/canvas.rs](../src/ui/canvas.rs)、[src/ui/edit_chrome.rs](../src/ui/edit_chrome.rs)、[src/ui/icons.rs](../src/ui/icons.rs)
  - 拖拽移动/缩放（拖拽卡片 0 纹理重烘焙）、从悬浮连接点拖线建连线或拖到空白弹出「新建并连上」菜单；
  - 左侧垂直创建工具条（`V/T/I/C/S` + 标签/框/形状）、选中元素上方浮动工具栏（样式色板、字号、代码语言/行号、连线出入口/标签/反转、多选连线/合步、从此播放）、右键上下文菜单、空画布引导提示、底部轻量 Toast。

### Phase 4：行内编辑、播放顺序面板与核心体验打磨（`cdd8e93`）
1. **无框实时 Markdown 行内编辑**：
   - 新增 [src/model/markdown.rs](../src/model/markdown.rs)、[src/ui/text_field.rs](../src/ui/text_field.rs)（原生 macOS 中文 IME 支持）、[src/ui/inline_editor.rs](../src/ui/inline_editor.rs)。
   - `Text`、`Sticky`、`Image` 卡片统一到单一 `markdown: String` 正文字段，双击卡片直接原位无框编辑并实时渲染层级排版；修复代码块缩小时按比例缩放（`wrap_width_px: None` + `overflow_hidden()`）。
2. **砍掉卡片内部逐条/逐行揭示（`breaks` / `sub`）**：
   - 全链路移除卡片内列表和代码逐行停顿逻辑（`model/board.rs`、`engine/player.rs`、`ui/play_anim.rs`、`ui/card_cache.rs`、`ui/node.rs`、`ui/edit_chrome.rs`），单张卡片只烘焙一张纹理，节奏完全回归「卡片 / 卡片分组」维度。
3. **可收起左侧「播放顺序」面板（`⌘\`）**：
   - 新增 [src/ui/order_panel.rs](../src/ui/order_panel.rs)，默认收起为左上角胶囊；展开后开启画布步序徽章、自动右移左侧工具条并调整 `⇧1` 适配留白；
   - 点击步序/卡片芯片选中并 600ms 平滑飞镜聚焦；支持指针拖拽实现步序重排、组内调序、合并进同一步、拖到缝隙拆为独立一步。
4. **播放与编辑体验打磨**：
   - 长按 `F`（≥450ms）**锁存全景**：松开 `F` 后保持全景展开，可从容点击任意卡片跳转，或短按 `F` / `Esc` 回到当前步；
   - 未播放卡片压低至 `0.16` 透明 + 细虚线外框，未播放连线改为虚线，视觉主次更清晰；
   - 全景点击跳转 / `Home` / `End` 直接一步到位结算中间元素，仅保留平滑飞镜，杜绝多余重播动画；
   - 选中卡片边框缩放改为**纯 GPU 悬停亮起把柄**（边中点蓝底白边胶囊、四角蓝底白边圆点），零光标闪烁、无 hack 补丁；
   - 悬浮连接点改为**仅单选卡片时显示**，且外扩距离与圆点直径随缩放比例（`√scale`）平滑自适应；
   - 浮动工具栏移除删除按钮（直接用键盘 `⌫`/`Delete` 或右键删除），单选自由元素不再弹出空浮条。

---

## 3. 已确认的产品与交互决策（相对初版 `docs/` 的更新）

> 新对话中请严格遵守以下已由用户拍板的决策，**不要回退回初版设计**：

1. **不做卡片内部逐条/逐行揭示**：节奏停顿只发生在卡片与卡片分组（Step）层面，卡片内部内容一次完整出现。
2. **统一 Markdown 正文**：`Text` / `Sticky` / `Image` 共用单一 `markdown: String` 和同一套无框实时 Markdown 渲染/编辑体验。
3. **播放顺序面板默认收起、步序徽章跟随面板开关**：面板收起时画布零步序角标干扰，展开时统一管理所有播放步骤（浮动工具栏里不再放任何步序/揭示按钮）。
4. **长按 `F` 锁存全景 + 跳转无重播动画**：松开 `F` 不自动弹回；点选目标卡片后元素状态一步到位，仅镜头平滑飞过去；短按 `F` 或 `Esc` 退出全景。
5. **大道至简，拒绝打补丁**：
   - 边框缩放用轻量 GPU 悬停把柄反馈，不跟 `gpui_macos` 的 `resetCursorRects` 硬碰硬；
   - 连接点只在单选卡片时出现，随画布缩放自适应距离与大小；
   - 浮动工具栏不放删除按钮。

---

## 4. 当前代码结构速览

```text
src/
  main.rs                 应用入口、窗口创建与快捷键注册
  lib.rs                  Crate 根模块导出
  model/                  纯数据结构与序列化（零 GPUI 依赖）
    types.rs              UUID 强类型 ID、枚举、颜色/模板标识
    board.rs              Board / Node / Edge / FreeElement / 校验
    markdown.rs           轻量 Markdown 块与行内语法解析（Text/Sticky/Image 共享）
    sample.rs             内置 9 卡片中文示例画布
  engine/                 纯逻辑引擎（零 GPUI 依赖，全部配单元测试）
    camera.rs             对数缩放插值、自适应飞镜时长、网格参数
    geometry.rs           贝塞尔连线、自动选边、障碍避让、弧长裁剪
    highlight.rs          Tree-sitter 语法高亮与行内样式解析
    history.rs            撤销/重做快照栈
    ops.rs                BoardStore（所有文档修改与事务合批入口）
    player.rs             播放模式状态机
    editor.rs             编辑态选择、命中测试、缩放几何、对齐吸附
  theme/
    ui.rs                 应用界面 token（与画布模板解耦）
    template.rs           Beige 模板配色、排版度量与动效曲线
  platform/
    mod.rs                跨平台原生能力抽象
    mac.rs                CoreText + CoreGraphics Retina 卡片/文本烘焙
  ui/                     GPUI 视图层
    canvas.rs             CanvasView 主视图（编辑 + 播放状态调度与事件）
    card_cache.rs         内容哈希 Retina 纹理缓存与 Markdown/Code 排版
    node.rs               卡片、自由元素、吸附线、缩放把柄、连接点与拖线预览
    edge.rs               贝塞尔连线、实线/虚线、箭头与标签渲染
    edit_chrome.rs        左侧工具条、浮动工具栏、右键菜单、空画布引导
    order_panel.rs        可收起左侧「播放顺序」面板与指针拖拽排序
    text_field.rs         原生 macOS IME 多行/单行文本输入组件（后续 Settings 窗口复用）
    inline_editor.rs      无框实时 Markdown / 代码 / 标签原位编辑器
    play_anim.rs          播放模式元素/连线/HUD 动画时间线
    play_hud.rs           播放模式底部自动隐藏 HUD
    icons.rs              矢量图标绘制
```

---

## 5. 后续开发计划

### Phase 5：文件持久化、图片支持与应用壳层（下一步）
建议拆成以下小步，每步编译 0 警告、测试全绿并 `cargo run` 验收：

1. **Step 5.1 — `.telluma` 文件包读写与自动保存（纯逻辑优先）**
   - 新增 `src/engine/storage.rs`（纯逻辑 + 临时目录单元测试）：读写 `.telluma` 目录包（`board.json` + `assets/<sha256>.<ext>` + `thumb.png`），原子写防损坏，内容哈希去重与未引用资源清理；
   - 在 `CanvasView` 接入 1s 防抖 / 10s 兜底自动保存、窗口关闭前落盘与「另存为 / 打开」文件面板。
2. **Step 5.2 — 真实图片渲染、剪贴板粘贴与拖入导入**
   - 图片卡片内的真实图片直接通过 GPUI `window.paint_image` 渲染（不烘焙进 CoreGraphics 纹理，避免超大图爆内存），支持选图、缩放与裁切预览；
   - 实现 `⌘V` 智能粘贴（图片 → 新建图片卡写入 `assets/`；多行代码特征 → 新建代码卡；普通文字 → 新建文本卡）与拖入本地图片文件到画布。
3. **Step 5.3 — 全局设置模型、欢迎窗口与设置窗口**
   - 新增 `src/model/settings.rs`（`~/Library/Application Support/Telluma/settings.json`：最近文件列表、默认模板、默认署名、播放时隐藏鼠标选项等）；
   - 欢迎窗口（最近文件卡片缩略图网格、新建空白画布、打开示例画布、打开本地 `.telluma`）；
   - 设置窗口（`⌘,`，复用现有 `TextField` 的带框模式 `borderless: false`）。
4. **Step 5.4 — macOS 原生菜单栏与画布署名**
   - 接入 GPUI 原生 macOS 菜单栏（文件 / 编辑 / 视图 / 播放 / 窗口）；
   - 实现画布右下角署名浮层与点击编辑弹窗（单画布署名修改经由 `BoardStore` 可撤销）。

### Phase 6：macOS 原生平台层（`src/platform/mac.rs`）
参考 [docs/macos-and-gpui.md](macos-and-gpui.md) 集中封装在 `src/platform/mac.rs`：
1. 读取系统强调色 `NSColor.controlAccentColor` 并监听 `NSSystemColorsDidChangeNotification`，实时驱动 `UiTheme::with_accent`；
2. 最大 16:9 内容区窗口适配（`⌥⌘R`，基于当前屏幕 `NSScreen.visibleFrame`）；
3. 播放模式键盘翻页自动隐藏鼠标（`NSCursor.setHiddenUntilMouseMoves(true)`）及「播放时始终隐藏鼠标」设置项。

---

## 6. 给新对话的接续指引

1. 开工前先读 [AGENTS.md](../AGENTS.md)、[CLAUDE.md](../CLAUDE.md) 和本文档；写 Phase 5/6 对应功能前，再精读对应规格文档（`docs/data-model.md`、`docs/app-shell.md`、`docs/macos-and-gpui.md`）。
2. 查 GPUI API 请直接看本地锁定版本源码：`~/.cargo/git/checkouts/zed-*/b525067/crates/gpui/`。
3. 保持小步推进：每完成一个小步骤运行 `cargo build && cargo test --lib`（确保 **0 warnings** 且全部测试通过），然后请用户 `cargo run` 实测确认再继续。
