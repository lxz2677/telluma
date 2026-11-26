# Telluma 开发进度与交接文档

> 本文档记录从 Phase 0 至今的每一步开发进度、已确认的产品/交互决策与当前代码架构。新开对话可直接阅读 [AGENTS.md](../AGENTS.md)、[CLAUDE.md](../CLAUDE.md) 与本文档无缝接续开发。

---

## 1. 阶段进度总览

| 阶段 | 内容摘要 | 状态 | Commit |
| --- | --- | --- | --- |
| **Phase 0** | 工程搭建、GPUI 依赖锁定、模块骨架 | ✅ 完成 | `63dc478` |
| **Phase 1** | 纯逻辑内核（`model/` + `engine/` + `theme/` + 完整单元测试） | ✅ 完成 | `63dc478` |
| **Phase 2** | 统一 Retina 画布渲染引擎（CoreGraphics/CoreText）+ 完整播放模式 | ✅ 完成 | `63dc478` |
| **Phase 3** | 画布编辑交互（选择、缩放、吸附对齐、连线、左侧工具条、浮动工具栏、右键菜单） | ✅ 完成 | `2fda79f` |
| **Phase 4** | 无框实时 Markdown 编辑、可收起「播放顺序」面板、播放与编辑体验打磨 | ✅ 完成 | `cdd8e93` |
| **Phase 5** | `.telluma` 单文件 ZIP 归档与自动保存、真实图片渲染与导入、欢迎/设置窗口、原生菜单栏、标题栏重命名与画布署名 | ✅ 完成 | `2d008f7` |
| **Phase 6** | macOS 原生平台层（系统强调色监听、最大 16:9 窗口 `⌥⌘R`、播放隐藏鼠标）+ 快捷键总览 `⌘/` + 播放丝滑预热与编辑打磨 | ✅ 完成 | `24ab482` |
| **Phase 6.5** | 交互式「使用指南」示例画布、锁定成组 (`⌘G`) 与多选对齐分布图标栏、片尾全景单按 `Esc` 退出、程序坞实时图标与 `.telluma` `manifest.json` 版本号 | ✅ 完成 | `3512962` |
| **Phase 7** | macOS `arm64` `.app` + `.dmg` 一键打包脚本（`AppIcon.icns` + `.telluma` 访达双击关联 + `on_reopen`）与播放聚焦附属框/标签安全留白修复 | ✅ 完成 | `10a782e` |
| **Phase 8** | 单文件离线播放模式 HTML 导出（1:1 播放体验 + 翻页笔/移动端触屏手势、`文件 › 导出为 › HTML 演示…`、`⇧⌘E` 极简导出弹窗与 9 色色板/扩展 Markdown） | ✅ 完成 | `cdd8079` |
| **Phase 9** | Telluma 内置 MCP 服务（`Telluma --mcp`）+ 4 模式自动布局引擎（含 360° 放射 `radial`）+ 配套 Skill + 设置「Agent 接入」页签 | ✅ 完成 | `8c0c96f` |
| **Phase 10** | 中英双语国际化（默认跟随 macOS 系统语言 + 设置「通用」热切换无需重启 + 地道英文文案 + 英文交互式「使用指南」+ 离线 HTML 随应用语言导出） | ✅ 完成 | `60db6af` |
| **Phase 11** | 全局统一深色模式（跟随系统 / 浅色 / 深色 + 米黄暖炭黑同度量深色面 + 编辑态太阳/月亮一键切换 + 离线 HTML 同步）与「首页 / Home」闭环交互优化 | ✅ 完成 | `12d1571` |
| **Phase 12** | 播放顺序步骤自定义命名、父级章节分组、模板化顶部章节进度条（深浅色双适配 + 1:1 离线 HTML 导出 + 内置 MCP / Skill / 双语使用指南同步） | ✅ 完成 | `36b6fc2` |
| **Phase 12.5** | 三级标题/二级嵌套列表/Markdown 表格、等距吸附引导线、锁定组外框连线、步骤复访（Revisit）与竖/宽屏聚焦打磨 | ✅ 完成 | `f45d685` |
| **Phase 13** | 工程瘦身与高频体验打磨：6 个超大文件模块化拆分、多格式图片宽高嗅探、MCP 外部修改热重载与防覆盖、5 色语义同源分组框、画布内复制/复刻/克隆、分组框整面点选拖动、多选连线/合步双向状态切换与 MCP/Skill 能力升级 | ✅ 完成 | `4a92f46` |
| **Phase 14（阶段 A + B）** | 桌面播放态追平离线 HTML（自由缩放/平移与一键归位、顶部章节条悬停预览与跳章、长画布 >24 步紧凑进度胶囊）+ 编辑态顺手操作（`Shift + 拖空白` 叠加交叉框选、`⌘F` 顶部轻悬浮画布搜索与飞镜聚焦） | ✅ 完成 | `b901275` |
| **Phase 15（阶段 C 全闭环）** | 演讲讲稿（`step_notes` + 底部悬浮讲稿栏 `⌥⌘N` + MCP 同步）+ 桌面独立演讲者窗口（`PresenterWindow`：`NSWindowSharingNone` 隐身、单屏提词条 / 多屏实时双画面预览、满血 120 FPS）+ 离线 HTML `#presenter` 双屏同步、隐私讲稿勾选与首页深浅色实时缩略图 | ✅ 完成 | `31a9c04` |
| **Phase 16（阶段 D1a 全量）** | 卡片表面形态（`Solid`/`Outline`/`Plain`/`Callout`）、居中对齐、图片外框（`Window`/`Polaroid`）、微倾角与组复访 + 3 种原子小组件（`Stat`/`Bar`/`Stamp`，左侧 `+` 轻弹层）+ `1200×750` 真实画布高清封面缩略图（智能聚焦开篇）+ 全工具栏地道中英双语悬停提示 | ✅ 完成 | `00d7000` |
| **Phase 17（阶段 D1b + 重构）** | 3 套 100% 同构多模板（`Beige`/`Slate`/`Editorial`，浅/深共 6 套主题）+ 右上角 3 圆点轻胶囊热切换 + 离线 HTML / MCP / Skill 同步 + 新版双语交互式使用指南 + `platform/` 跨平台架构重构（全仓业务层零 `target_os`） | ✅ 完成 | `10221c6` / `c17bb5c` / `c6f5b9a` |
| **Phase 18（阶段 D2 全量）** | MCP 离屏真实画布预览 `render_preview`（全图 `overview` 16:10 + 真实播放态 `step` 16:9 浅/深双色 + 内嵌多模态 PNG 与可选 `output_path` 落盘导出）+ 多风格模块化 Skill（薄核心 `SKILL.md` 默认直出路由 + `references/styles/{storytelling,tech-arch,editorial-manifesto}.md` + 整目录安装且升级保留用户自定义风格） | ✅ 完成 | `f4f35ff` |
| **Phase 19（版本发布与自动更新）** | 版本化与全自动发版链路（`CHANGELOG.md` + `examples/release_sign.rs` Ed25519 签名清单生成 + 升级 `scripts/package-macos.sh` 产出 `.dmg` & `.zip` + `.github/workflows/release.yml` 打 tag 自动编包上传 Cloudflare R2 与私有 Release 归档）+ 纯 Rust 方案 2 应用内自动更新引擎（`src/engine/updater.rs` + macOS 原地原子替换与自动回滚 + 设置「通用 › 软件更新」/ 菜单 `检查更新…` / 首页版本角标，统一对接主站 `https://telluma.app/api/updates` 与 `/download`） | ✅ 完成 | `676e4d7` |
| **Phase 20（二维无限画布布局与镜头多样性）** | 布局引擎升级为 6 模式：新增导演级二维相对方位漫游 **`story_map`**（支持 `step_layouts` 的前置锚点 `from`、8 方位 `dir`、复访锚定与单调避碰 0 重叠，省略时自动按连线/章节分支）与全自动二维章节蛇形地图 **`chapter_map`**（全景贴合 16:9）；新增 7 种步内构图 `StepArrange`（含 `hero_left` / `hero_right` / `hero_top` / `grid`）、宽屏截图自适应默认宽（`540–600px`）、`inspect_board` 返回实测 `h` 及模块化 Skill 空间分镜与反雷同自检升级 | ✅ 完成 | *(待提交)* |

- **当前分支**：`main`（除非用户明确要求，不要自动 `git push`）。
- **验证基线**：`cargo check --all-targets && cargo test --lib` 保持 **0 warnings，151/151 单元测试全绿**（另有 1 个需 loopback socket 的本地 HTTP 联调测试标记 `#[ignore]`）。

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

### Phase 5：文件持久化、真实图片、应用壳层与画布署名
1. **Step 5.1 — 跨平台单文件 ZIP `.telluma` 容器与自动保存**：
   - 新增 [src/engine/storage.rs](../src/engine/storage.rs)（纯逻辑 + 单元测试）：`.telluma` 采用标准单文件 ZIP 容器（`document.json` Deflated + `thumbnail.png` Stored + `assets/<sha256>.<ext>` Stored，统一 `/` 内部路径），天然兼容 macOS 与未来 Windows；同目录临时文件原子重命名防损坏、内容哈希去重、保存时自动清理孤儿资源；
   - 接入 1s 防抖 / 10s 兜底自动保存、未命名草稿目录（`dirs::data_dir()/Telluma/drafts/`）、窗口关闭 / `⌘Q` 自动落盘，以及 `⌘N` / `⌘O` / `⌘S` / `⇧⌘S` 原生文件面板。
2. **Step 5.2 — 真实图片渲染、`⌘V` 智能粘贴、拖入与选图/换图**：
   - 图片卡片直接经 GPUI `window.paint_image` 渲染真实图片（原图等比缩放、圆角裁切，编辑说明文字时图片持续可见），浮动工具栏提供「选图 / 换图」；
   - 实现 `⌘V` 智能粘贴（剪贴板位图 / Finder 图片路径 → 图片卡写入 `assets/`；代码 / JSON → 自动识别语言建代码卡；普通文本 / Markdown → 文本卡）与 Finder 拖入图片文件。
3. **Step 5.3 — 全局设置、缩略图、欢迎窗口与设置窗口**：
   - 新增 [src/model/settings.rs](../src/model/settings.rs)（跨平台 `settings.json` 持久化）、[src/ui/thumbnail.rs](../src/ui/thumbnail.rs)（`480×300` PNG 缩略图生成器）、[src/ui/app_state.rs](../src/ui/app_state.rs)（多窗口协调、`⌘,` / `⌘W` / `⌘Q`）；
   - 新增 [src/ui/welcome.rs](../src/ui/welcome.rs)（`880×560` 双栏欢迎页、结合原型双节点叙事意象与系统蓝米配色的新矢量 Logo、带真实缩略图的最近文件列表）与 [src/ui/settings_window.rs](../src/ui/settings_window.rs)（`720×640` 纯 GPUI 跨平台单实例设置窗口，三标签页「通用 · 署名 · 播放」、统一 SF-Symbols 风格细线图标、平台下拉菜单、官方风格 YouTube / 𝕏 等内置矢量图标、自定义图标上传）。
   - 启动默认按 macOS 习惯重开上次画布，未开启或无上次文件时打开欢迎窗口。
4. **Step 5.4 — macOS 原生菜单栏、标题栏重命名与画布署名**：
   - 接入 GPUI 原生顶部菜单栏（`Telluma / 文件（含动态打开最近与重命名）/ 编辑（含 ⌘A 全选）/ 显示 / 播放 / 窗口`）；
   - 支持点击画布标题栏（或菜单 `文件 › 重命名…`）原地重命名并安全重命名磁盘 `.telluma` 文件且同步最近列表；
   - 实现编辑/播放双态画布角落署名浮层（实时订阅全局设置、支持纵向/横向排列与等宽图标槽对齐、编辑态点击弹窗单画布开关与位置覆盖，修改经由 `BoardStore` 可撤销）。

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
   - 浮动工具栏不放删除按钮；
   - 设置窗口用纯 GPUI 实现（天然复用至未来 Windows），签名页不保留冗余的 16:9 小预览框（真实画布本身即实时预览）。
6. **跨平台单文件 ZIP `.telluma`**：弃用 macOS 独占目录 Bundle，改用单文件 ZIP 容器（见 `docs/data-model.md`），为未来 Windows 分发零阻碍铺路。
7. **署名存储与排版**：
   - 当前采用「方案 A」：署名内容与自定义图标仅存本机全局 `settings.json` + `icons/`，`.telluma` 仅存单画布可见性与角落覆盖（未来如需分发带作者署名的公开课件，再按可选快照字段无痛扩展）；
   - 顶栏顺序为「通用 · 署名 · 播放」；支持官方风格内置矢量图标（YouTube / 𝕏 / B 站 / 抖音 / 小红书 / 网站 / 邮箱）与自定义 Logo 上传；支持纵向（默认，等宽图标槽垂直对齐）与横向排列切换。
8. **多选浮条纯图标化与锁定成组**：
   - 多选浮动工具栏的对齐（6 向）、等距分布（水平/垂直，≥3 项时出现）与锁定/解锁按钮全部采用直观纯图标，不堆砌文字标签；
   - 锁定成组支持任意卡片与自由元素混编（如把自由标题文字锁在卡片上方一起移动），点击任一成员整体选中拖动，双击仍可直接原地编辑该成员。
9. **文件包双层版本号**：`.telluma` ZIP 顶层固定写入 `manifest.json`（`format_version` / `board_version` / `app_version`），独立于内部 `document.json` 的 `version`，便于后续容器级结构演进与旧文件向后兼容。
10. **单文件播放模式 HTML 导出（Phase 8）**：
    - 严格**仅包含播放模式**（不做浏览器端编辑），视觉、动效与交互尽量 **1:1 对齐客户端播放体验**，定位为可放到任意电脑、平板或手机浏览器离线讲课的演示文件；
    - 入口仅放在顶部菜单栏二级菜单 **`文件 › 导出为 › HTML 演示…`（`⇧⌘E`）**，不在画布角落增加按钮噪音；
    - 导出弹窗支持自由勾选 **`包含画布署名`** 与 **`导出后在浏览器中打开`**；
    - 支持**自由缩放平移与一键归位（方案 A）**：外接鼠标滚轮直接以指针为中心缩放、Mac 触控板双指捏合缩放 + 双指滑动平移、左键拖拽平移、`+`/`-`/`0` 缩放与归位、双击空白/点击缩放比/`Esc`/翻页均丝滑飞回演示轨道，且自由漫游期间保持未播内容不剧透；
    - 支持手机 / 平板触屏手势（双指无级捏合缩放+平移、放大态单指自由拖动、常规态左右滑翻页、双击空白归位、长按全景按钮进入全图幽灵跳转、安全区适配）。
11. **Telluma 内置 MCP 服务 + 配套 Skill（Phase 9）**：
    - 通过单一可执行文件 `Telluma --mcp` 直接启动标准 stdio JSON-RPC 2.0 MCP 服务（不启动任何 GUI 窗口），复用 Telluma 自身的 `model/`、`engine/`（自动布局、校验、ZIP 归档、HTML 导出）、CoreText 精确测高与缩略图生成，**绝不让 Agent 手拼 `.telluma` ZIP/JSON**；
    - 模板能力采用**动态查询**（`list_templates` + `tools/list` 动态枚举），未来新增模板/卡片类型/配色后 Agent 自动感知，无需手改 Skill；
    - 自动布局引擎支持 4 种模式：`flow_horizontal`（默认左→右）、`flow_vertical`（上→下）、**`radial`（首步居中、其余步骤 360° 放射扩散并自动避碰）** 与 `manual`；
    - 配套单一真源 `skills/telluma/SKILL.md` 内嵌进二进制（`include_str!`）并随 `.app` Resources 打包，设置窗口新增第 4 个页签 **「Agent 接入」**，支持 Antigravity 一键配置 MCP 与一键安装 Skill，以及通用客户端 JSON/Skill 一键复制。
12. **拉框多选交互（`Shift + 拖空白`）**：
    - 统一 `Shift` 为多选修饰键（`Shift + 点击` 逐个加选、`Shift + 拖空白` 拉框多选），普通左键拖空白保持平移画布不变，零破坏现有手感；
    - 采用**叠加选中 + 交叉命中**（保留原有已选元素，框碰到元素边缘即纳入选中）。
13. **讲稿与演讲者视图（单屏录屏 + 双屏投影 + 离线 HTML 统一闭环）**：
    - **数据与编辑入口（方案一）**：`Board` 新增向后兼容的可选字段 `step_notes: Vec<String>`（与 `step_names` 同构，MCP 同步读写）；默认完全收起、画布零常驻控件；通过 `⌥⌘N`、顶部菜单 `显示 › 显示/隐藏演讲讲稿` 或左侧播放顺序面板的步骤备注小图标/底部开关，在画布底中展开可收起轻悬浮讲稿栏（单步撤销、`⌥⌘[`/`⌥⌘]` 切步同步飞镜、点击画布卡片或顺序面板双向同步、聚焦镜头自动避让底栏留白）；
    - **桌面独立演讲者窗口（`PresenterWindow`）**：默认开启 macOS 原生 `NSWindowSharingNone`（录屏隐身），与主播放窗实时双向同步，支持两种形态一键切换：
      - **紧凑提词条（单屏录屏）**：置顶半透明浮条，可放屏幕顶部正对摄像头，仅显示「当前讲稿 + 下一步标题预告 + 计时器」；
      - **完整演讲者视图（双屏 / 外接投影仪）**：左侧「当前画面预览 + 下一步预览」，右侧「大字讲稿」，顶部「章节/步数与计时器」，观众看外接大屏、讲者看本机屏幕即可全程脱稿；
    - **离线 HTML 导出同步支持**：仅当画布写过讲稿时，导出弹窗出现 `包含演讲讲稿` 勾选（发给观众可不勾选保护隐私，自带去讲课可勾选）；播放端通过 `window.open('#presenter')` + `postMessage` 实现纯离线 `file://` 双屏演讲者视图与双向翻页同步。
14. **多模板架构原则（路线 B：同构换气质，不锁死模板）与「基础小组件拼镜头」延伸思路**：
    - 所有画布模板保持**数据结构与卡片类型完全同构**，通过底纹、卡片材质/边框、字体搭配、9 色色板、连线风格与进度条风格拉开强烈视觉气质差异，并支持**已有画布随时一键无损切换模板**；
    - 绝不为单一模板绑死专属卡片类型（避免画布被锁死及渲染/HTML/MCP 五条链路复杂度爆炸）；未来若需更强展示冲击力（如类 PPT 大标题封面），统一做成全模板通用的轻量排版能力；
    - **【待后续继续深入讨论】基础卡片样式 / 原子小组件 + 「合步 = 一个镜头」思路**：依托 Telluma「多卡合步（`G`）即单步镜头」的天然特性，与“全局画布皮肤模板”正交解耦，考虑补充少量高复用基础形态/小组件供自由拼镜头（自动继承所有模板色板与深浅色），候选方向包括：
      - 现有卡片轻重扩展：文字卡 3 档容器轻重（`实底 / 细线框 / 无框裸排`）+ 左/居中对齐、图片卡可选极简窗口顶栏框；
      - 原子小组件卡片：指标大字卡（`Stat/Metric`）、引言/重点结论条（`Callout/Quote`）、极简比例对比条（`Bar`）；
      - **备注**：用户明确提出**以后还要再专门聊这个问题**，进入阶段 D 实施前需先和用户复盘确认具体要加哪些基础小组件，以及「基础小组件拼镜头」与「新增换皮模板」的优先级顺序。
15. **明确不做与暂缓的功能（保持产品克制）**：
    - **明确不做**：图片原位裁剪（系统截图工具已足够顺手，直接粘贴后缩放即可）、按步骤导出 PNG 序列与 PDF 讲义；
    - **暂缓**：代码卡语言扩展与静态高亮行、播放态临时光标聚光/淡出画笔。
16. **画布内复制、复刻与 `⌥+拖拽` 克隆**：
    - 支持 `⌘C`/`⌘V`（使用 GPUI 剪贴板 `metadata`，同画布/跨画布窗口完整复制卡片、自由元素、内部连线、锁定组与嵌入图片资源，复制到外部软件时自动回落为纯文本，与外部截图/文本 `⌘V` 智能粘贴零冲突）、`⌘D` 原位偏移复刻、`⌥+拖拽` 直接拖出副本；
    - 复制出的新卡片自动插入到**原卡片所在步骤的紧邻下一步**（保持同步骤分组、章节归属与自定义步骤名对齐，单步 `⌘Z` 整体撤销）。
17. **Skill 模块化多风格架构与「去 AI 味」演进原则**：
    - **核心反思**：单一「大一统通用死板 Skill」会把 Agent 限制在一种平均化模板里，反而束缚 Telluma 无限画布的表达力；官方 Skill 应定位为「**薄核心规则 + 按需加载的多风格预设 + 用户自定义扩展**」，并与 MCP 服务保持解耦（进阶用户可只装 MCP 搭配自建 Skill，互不强绑）。
    - **三层可扩展结构**：
      1. **薄核心 `SKILL.md`**：只沉淀底层通用事实（MCP 工具工作流、防重叠/16:9 视口物理约束、去 AI 模板底线）与**创作前风格路由**：开做前先向用户确认风格偏好（若用户已在指令里明确说明则不打扰）；
      2. **多套差异化内置风格预设（`skills/telluma/references/styles/*.md`，按需读取，不污染全局上下文）**：每套风格在信息密度、布局倾向、卡片形态、配色克制度与叙事节奏上真正拉开差距（如：口播/录屏教学型、工程架构/源码拆解型、观点碰撞/方案对比型、全景发散/思维导图型）；
      3. **自定义风格兜底与扩展**：若内置风格都不满足，明确引导用户描述或提供自己的风格规范（甚至可通过 `inspect_board` 参考已有 `.telluma` 画布风格），支持用户自建/覆盖专属风格。
    - 待用户深度实测收集具体样本后，在 Step D2 结合 `render_preview` 视觉自检工具一并落地。

---

## 4. 当前代码结构速览

```text
src/
  main.rs                 应用入口、`--mcp` 无头分流、窗口创建与快捷键注册
  lib.rs                  Crate 根模块导出
  i18n/                   编译期类型安全中英双语模块（零 GPUI 依赖）
    mod.rs                LanguagePreference / Lang 解析与核心单测
    menu.rs               顶部原生菜单栏与「首页 / Home」文案
    settings.rs           设置窗口 4 页签文案
    canvas.rs             画布 UI、顺序面板、弹窗、右键菜单、Toast 与 HTML 导出文案
  mcp/                    内置 stdio MCP 服务端（8 个工具）与多客户端一键接入
    mod.rs                stdio JSON-RPC 2.0 主循环、SKILL 内嵌与端到端单测
    installer.rs          Antigravity / Codex / 通用客户端配置与 Skill 安装器
    schema.rs             动态工具 Schema 定义
    tools.rs              8 个语义化画布工具实现
    measure.rs            节点构造、引用解析与 CoreText 精确测高
  model/                  纯数据结构与序列化（零 GPUI 依赖）
    types.rs              UUID 强类型 ID、枚举、外观/颜色/模板标识
    board.rs              Board / Node / Edge / FreeElement / Chapter / 校验
    markdown.rs           轻量 Markdown 块（含 H3、二级嵌套列表、表格）与行内语法解析
    settings.rs           跨平台全局设置、最近文件列表与署名配置（settings.json）
    sample.rs             内置示例画布（测试夹具 `sample_board` + 双语「Telluma 使用指南」`guide_board_for`）
  engine/                 纯逻辑引擎（零 GPUI 依赖，全部配单元测试）
    camera.rs             对数缩放插值、自适应飞镜时长、网格参数
    geometry.rs           贝塞尔连线、自动选边、锁定组外框连线、障碍避让、弧长裁剪
    highlight.rs          Tree-sitter 语法高亮与行内样式解析
    history.rs            撤销/重做快照栈
    layout.rs             4 模式防重叠自动布局引擎（flow_horizontal / flow_vertical / radial 360° / manual）
    ops.rs                BoardStore（所有文档修改、事务合批与可撤销外部重载入口）
    player.rs             播放模式状态机（含复访步骤与章节进度）
    presenter.rs          演讲者视图纯逻辑（计时器、步骤摘要、多屏智能放置与 16:9 实时预览相机）
    editor/               编辑态纯逻辑引擎
      mod.rs              EditorState、选择状态、常量与单测
      hit_test.rs         端口 / 缩放把柄 / 连线 / 分组框 / 卡片命中测试与拉框交叉命中
      snap.rs             对齐吸附、等距分布吸附与缩放几何约束
      factory.rs          默认元素工厂、对齐分布增量、锁定组与智能粘贴分类
      search.rs           编辑态画布搜索（按播放顺序排序与命中定位）
    export_html/          单文件离线播放模式 HTML 导出引擎
      mod.rs              Rust 预渲染（Markdown/高亮/Base64/SVG）与 HTML 组装
      player.css          离线播放器样式表（浅/深双色 + 移动端适配）
      player.js           原生 JS 播放内核（飞镜、缩放归位、触屏手势、章节条、主题同步）
    storage.rs            跨平台单文件 ZIP .telluma 归档读写、多格式图片宽高嗅探与外部变更检测
  theme/
    ui.rs                 应用界面 token（浅/深双色，与画布模板解耦）
    template.rs           模板体系结构、Beige 浅/深主题、配色槽位与动效曲线
    presets.rs            Slate（工程岩灰）与 Editorial（画报墨白）同构浅/深主题
  platform/
    mod.rs                跨平台门面 API、DrawOp / TextRasterSpec 类型与跨平台渲染契约测试
    common.rs             纯跨平台通用计算（16:9/提词窗定位、旋转留白、纹理限幅、UTF-16/文字装饰几何、BGRA↔PNG）
    icon.rs               Telluma 品牌 Logo 跨平台 DrawOp 绘制配方（复用 rasterize_surface_png）
    mac/
      mod.rs              macOS 后端导出入口
      renderer.rs         CoreText + CoreGraphics 离屏光栅化与测高后端
      shell.rs            纯 AppKit 桌面壳层（语言、强调色监听、16:9 窗口、隐身提词窗、Dock 图标、光标、open）
  ui/                     GPUI 视图层
    app_state.rs          SettingsStore / UiThemeStore 全局实体、多窗口协调与 macOS 原生菜单栏
    welcome.rs            880×560「首页 / Home」窗口（新矢量 Logo + 带缩略图最近文件列表）
    settings_window/      720×640 跨平台单实例设置窗口
      mod.rs              窗口壳、Tab 栏与通用开关控件
      general_playback.rs 「通用」与「播放」页签
      signature_tab.rs    「署名」页签与自定义图标上传
      agent_tab.rs        「Agent 接入」页签（多客户端安装与配置片段）
    thumbnail.rs          480×300 画布 PNG 缩略图生成器
    canvas/               CanvasView 主视图（编辑 + 播放）
      mod.rs              CanvasView 状态定义、快捷键注册、缓存与标题重命名
      render.rs           GPUI `Render` 主视图树组装
      input.rs            编辑命令、键盘/滚轮/捏合/指针拖拽手势
      playback.rs         播放生命周期、聚焦同步、纹理预热与播放动作
      inline.rs           无框实时行内编辑器与播放顺序面板联动
      persistence.rs      自动保存、外部变更热重载、文件面板与剪贴板/图片导入
      chrome.rs           右键菜单、浮动工具栏、对齐分布与锁定成组
      overlays.rs         角落署名浮层、快捷键总览与 HTML 导出弹窗
    card_cache.rs         内容哈希 Retina 纹理缓存与 Markdown/Code 排版
    node.rs               卡片、真实图片、自由元素、吸附线、缩放把柄、连接点与拖线预览
    edge.rs               贝塞尔连线、实线/虚线、箭头与标签渲染
    edit_chrome.rs        左侧工具条、浮动工具栏、右键菜单、空画布引导
    order_panel.rs        可收起左侧「播放顺序」面板（步骤命名、章节分组、复访与指针拖拽排序）
    text_field.rs         原生 macOS IME 多行/单行文本输入组件（画布编辑 + 设置表单共用）
    inline_editor.rs      无框实时 Markdown / 代码 / 标签原位编辑器
    play_anim.rs          播放模式元素/连线/HUD/进度条动画时间线
    play_hud.rs           播放模式底部自动隐藏 HUD 与顶部章节进度条
    presenter.rs          桌面独立演讲者窗口（紧凑隐身提词条 / 完整双画面控制台与主窗双向同步）
    icons.rs              Retina 矢量图标、Telluma Logo 与内置官方风格平台图标
```

---

## 5. Phase 6 完成详情与后续演进方向

### Phase 6：macOS 原生平台层与体验收尾（✅ 已完成）
1. **macOS 原生平台能力（[src/platform/mac.rs](../src/platform/mac.rs) + [src/platform/mod.rs](../src/platform/mod.rs)）**：
   - **最大 16:9 录屏窗口适配（`⌥⌘R`）**：纯逻辑 `compute_max_16_9_rect` 计算当前 `NSScreen.visibleFrame` 内最大精确 16:9 内容区并居中，经 `NSOperationQueue::mainQueue()` 投递 `setFrame` 避免 GPUI 重入黑边；同步联动设置项「进入播放时自动调为最大 16:9」；
   - **窗口缩放等比联动镜头**：新增 `Camera::scale_for_viewport_resize`（[camera.rs](../src/engine/camera.rs)），调整窗口尺寸或按 `⌥⌘R` 时自动按新视口等比缩放并保持中心对齐；
   - **播放自动隐藏鼠标**：键盘翻页调用 `NSCursor.setHiddenUntilMouseMoves(true)`，始终隐藏模式内置平衡守卫并在退出播放 / 关闭窗口 / `⌘Tab` 切屏 / 打开快捷键面板时自动恢复；
   - **系统强调色实时跟随**：启动读取 `NSColor.controlAccentColor` 并监听 `NSSystemColorsDidChangeNotification`（经 `async-channel` 驱动全局 `UiThemeStore`），所有已打开窗口实时变色。
2. **收尾体验与性能优化**：
   - 二进制名称首字母大写为 `Telluma`（`[[bin]] name = "Telluma"`）；
   - 新增全应用统一居中 **快捷键总览弹窗（`⌘/` + 顶部菜单 `帮助 › 快捷键`）**；
   - 修复放大时分组框标题、连线标签、自由标签行内输入框截断与底层标题重影问题（基于 GPUI 文本整形器实时测量宽度）；
   - 收紧浮动工具栏高度至 `30px` 与合理间距，并将图片卡浮动栏「选图/换图」文字替换为直观的矢量图片图标；
   - 播放长距离首次跳转丝滑优化：进入播放时一次性预热全部 `Standard (2x)` 卡片/标签纹理，飞镜期间锁 `2x` 不在途中触发 `4x` 主线程重绘。

### Phase 6.5：创作者高频体验打磨与工程健壮性（✅ 已完成）
1. **交互式「Telluma 使用指南」示例画布**：
   - 在 [sample.rs](../src/model/sample.rs) 新增 `guide_board()` 作为欢迎页「打开使用指南」与顶部菜单 `帮助 › 使用指南` 的内置说明书画布（完整覆盖核心概念、编辑排版、锁定排布与播放录屏技巧），保留原 `sample_board()` 作为引擎单测夹具；
   - 新增 `InlineCodeTone::Accent`（[card_cache.rs](../src/ui/card_cache.rs)），解决暖橙强调色卡片上行内代码胶囊与背景撞色问题。
2. **锁定成组（`⌘G` / `⇧⌘G`）+ 多选对齐与等距分布图标栏**：
   - 在 `Node` 与 `FreeElement` 新增可选 `group_id: Option<Uuid>`（[board.rs](../src/model/board.rs)），[editor.rs](../src/engine/editor.rs) 与 [ops.rs](../src/engine/ops.rs) 实现纯逻辑成组/解锁、单成员残组自动清理、6 向对齐与水平/垂直等距分布（全部支持撤销/重做）；
   - [icons.rs](../src/ui/icons.rs) 与 [edit_chrome.rs](../src/ui/edit_chrome.rs) 在多选浮动栏加入纯图标对齐、分布与锁定/解锁按钮，点击组内任一卡片/标签即可联动拖拽，双击照常编辑单个元素。
3. **片尾全景单按 `Esc` 直接退出播放**：
   - [player.rs](../src/engine/player.rs) 新增 `ending_overview` 状态：正常播完所有步骤进入片尾全景后，按一次 `Esc` 直接退出播放模式；演播中途手动短按/长按 `F` 查看全景时仍保持第一次 `Esc` 回到当前卡片、第二次退出。
4. **程序坞实时图标与 `.telluma` 顶层版本清单**：
   - [mac.rs](../src/platform/mac.rs) 新增 CoreGraphics 512×512 图标渲染与 `NSApplication::setApplicationIconImage` 注入，`cargo run` 启动时程序坞与 `⌘Tab` 立即显示 Telluma 图标而非 `EXEC`；
   - [storage.rs](../src/engine/storage.rs) 为 `.telluma` ZIP 新增 `manifest.json`（`format_version`、`board_version`、`app_version`），兼容读取无清单旧文件并在遇到更高 `format_version` 时给出友好升级提示。

### Phase 7：macOS `.app` + `.dmg` 正式打包、文件关联与聚焦留白优化（✅ 已完成）
1. **一键 macOS `arm64` 打包流程**：
   - 新增 [scripts/package-macos.sh](../scripts/package-macos.sh)、[packaging/macos/Info.plist.template](../packaging/macos/Info.plist.template) 与 [examples/export_icon.rs](../examples/export_icon.rs)；
   - 从 `Cargo.toml` 自动读取版本号，编译 `lto = "thin"` + `strip = "symbols"` Release 二进制，导出 `1024×1024` 图标生成多分辨率 `AppIcon.icns`，组装 `dist/Telluma.app`（~17 MB）并打包为带 `Applications` 拖放快捷方式的 `dist/Telluma-<version>-arm64.dmg`（~6.3 MB）；默认采用免费本地 Ad-hoc 签名，并预留 `SIGN_IDENTITY` / `NOTARY_PROFILE` 环境变量以便未来升级为 Apple Developer ID 公证版。
2. **`.telluma` 访达双击文件关联与原生生命周期**：
   - `Info.plist` 声明 `com.telluma.board`（`UTExportedTypeDeclarations` + `CFBundleDocumentTypes`）；
   - [storage.rs](../src/engine/storage.rs) 新增 `parse_open_url_to_path`（UTF-8 百分比解码），[main.rs](../src/main.rs) 接入 `on_open_urls`（访达双击 / 拖入程序坞图标 / 命令行传参）与 `on_reopen`（关闭全部窗口后点程序坞重开欢迎页），[app_state.rs](../src/ui/app_state.rs) 对已打开同路径文件直接聚焦防重复开窗。
3. **播放聚焦附属框/标签与多卡纵向安全留白**：
   - [player.rs](../src/engine/player.rs) 的 `target_camera` 自动纳入当前步骤的外层分组框（含顶部 `18px` 标题胶囊高度）、锁定成组的自由元素与紧贴卡片的文字标签；
   - [camera.rs](../src/engine/camera.rs) 多卡步骤改为按 HUD 安全高度（`vh - 140`）的 `88%` 适配，确保高卡片组顶部标题不被裁切、底部不被播放控制条遮挡。

### Phase 8：单文件离线播放模式 HTML 导出（✅ 已完成）
1. **纯逻辑 HTML 导出引擎（[src/engine/export_html.rs](../src/engine/export_html.rs)，零 GPUI 依赖）**：
   - 导出期直接复用 [markdown.rs](../src/model/markdown.rs) 与 Tree-sitter [highlight.rs](../src/engine/highlight.rs) 预渲染 4 种卡片（文字/图片/代码/便签）与 3 种自由元素（分组框/文字标签/椭圆圈注），零外部 CDN 与第三方 JS 依赖，100% 离线单文件运行；
   - 自动将 `.telluma` 内嵌图片及自定义署名图标 Base64 内联、内置平台矢量图标 SVG 内联，并对内联 JSON 中的 `</script>` 做安全转义；
   - 内置轻量原生 JS 播放引擎，1:1 复刻客户端 [camera.rs](../src/engine/camera.rs)（对数缩放飞镜、自适应时长、世界锁定点阵网格、多卡 HUD 安全留白）、[geometry.rs](../src/engine/geometry.rs)（加载后按实际 DOM 高度自动重算避障端口与三次贝塞尔连线，兼容跨平台字体差异）、[player.rs](../src/engine/player.rs)（步骤推进、短按/长按 `F` 锁存全景、点击已揭示/幽灵卡片窥视或直达跳转、`Home`/`End`/`Esc`）与 [play_anim.rs](../src/ui/play_anim.rs)（卡片上浮淡入、连线渐进绘出、橙色聚焦环与未播虚线态）；
   - **讲课与移动端触屏增强**：底部自动隐藏 HUD 增加全屏切换按钮（不支持 Fullscreen API 的 iPhone Safari 自动隐藏）、兼容无线翻页笔（`PageDown`/`PageUp`/`→`/`←`/`Space`）、键盘翻页自动隐藏鼠标光标；支持手机/平板触屏手势（左/右滑翻页、上滑/双指捏合切全景、长按底栏全景按钮进入全部幽灵卡片跳转、轻点空白切换底栏与刘海/安全区适配）。
2. **客户端菜单入口、导出弹窗与使用指南更新（[src/ui/app_state.rs](../src/ui/app_state.rs)、[src/ui/canvas.rs](../src/ui/canvas.rs)、[src/model/sample.rs](../src/model/sample.rs)、[src/platform/mod.rs](../src/platform/mod.rs)）**：
   - 顶部菜单栏新增二级子菜单 **`文件 › 导出为 › HTML 演示…`（`⇧⌘E`）** 并同步加入 `⌘/` 快捷键总览与内置「使用指南」画布，保持画布界面零噪音；
   - 居中导出弹窗支持自由开关 **`包含画布署名`** 与 **`导出后在浏览器中打开`**，确认后经系统原生保存面板原子写入 `.html` 并弹 Toast 提示（勾选后自动调用系统默认浏览器打开预览）。
3. **9 色低饱和纸感色板与扩展 Markdown + 可点击链接（客户端与 HTML 导出 1:1 同步）**：
   - [template.rs](../src/theme/template.rs) 与 [export_html.rs](../src/engine/export_html.rs) 在原有 5 个基础色外新增 4 个低饱和语义色：**鼠尾草绿（`sage`）**、**雾霾蓝（`sky`）**、**珊瑚粉红（`rose`）**、**浅丁香紫（`lavender`）**，浮动工具栏中以细竖线分组呈现；
   - [markdown.rs](../src/model/markdown.rs) 与 [highlight.rs](../src/engine/highlight.rs) 扩展支持 **`[文字](url)` 链接与裸网址自动识别**、`*斜体*`、`~~删除线~~`、`==荧光高亮==`、`---` 分割线、`- [ ]` / `- [x]` 任务清单勾选框，并在 [text_field.rs](../src/ui/text_field.rs) 接入**列表回车智能续编**（有序列表自动续号并顺延后续序号、无序列表/清单自动续前缀、空列表项再回车自动退出列表）；
   - [mac.rs](../src/platform/mac.rs)、[card_cache.rs](../src/ui/card_cache.rs) 与 [canvas.rs](../src/ui/canvas.rs) 基于 CoreText 精确计算链接字符热区，支持**客户端播放态直接点击打开外链**、**编辑态 `⌘+点击` 打开外链**，以及**导出 HTML 内原生 `<a target="_blank">` 点击打开**（仅允许 `http://`/`https://`/`mailto:` 安全协议）。

### Phase 9：Telluma 内置 MCP 服务 + 自动布局引擎 + 配套 Skill + 设置「Agent 接入」页签（✅ 已完成）
1. **纯逻辑自动布局引擎（[src/engine/layout.rs](../src/engine/layout.rs)，零 GPUI 依赖）**：
   - 支持 4 种布局模式：`flow_horizontal`（左→右叙事流）、`flow_vertical`（上→下阅读流）、**`radial`（第 1 步居中 `(0, 0)`，其余步骤沿 16:9 友好椭圆 360° 顺时针扩散并自动迭代扩径防重叠）** 与 `manual`；
   - 支持 `Frame` 自动包裹多卡（`wrap_nodes`）、`Label` 自动锚定在目标卡片上方、`Ellipse` 自动圈注目标卡片，以及 `relayout_board` 重排时自动反推已有分组框成员并同步更新位置尺寸。
2. **单二进制内置 MCP 服务端（[src/mcp.rs](../src/mcp.rs) + [src/main.rs](../src/main.rs)）**：
   - 启动参数检测 `Telluma --mcp` 后直接进入无头 stdio JSON-RPC 2.0 服务循环，不初始化 GUI；
   - 暴露 8 个语义化工具：`list_templates`（动态吐出模板、卡片类型、配色槽位、语言与布局模式，随模板演进零漂移）、`list_recent_boards`（列出最近打开与草稿中的 `.telluma`，避免 Agent 全盘搜索）、`create_board`、`inspect_board`、`edit_board`、`relayout_board`、`export_html`、`open_in_telluma`；
   - 在 macOS 上直接复用 `platform::measure_text_block`（CoreText）与客户端同度规精确测高，并用 `thumbnail::render_board_thumbnail_png` 生成 `480×300` 缩略图，确保 Agent 产出的 `.telluma` 打开即零重叠且在欢迎页直接显示高清预览。
3. **配套 Telluma Skill 与设置「Agent 接入」页签（[skills/telluma/SKILL.md](../skills/telluma/SKILL.md) + [src/ui/settings_window.rs](../src/ui/settings_window.rs) + [src/ui/icons.rs](../src/ui/icons.rs)）**：
   - 编写标准 Agent Skill（内嵌于 `TELLUMA_SKILL_MD` 并同步拷贝进 `.app/Contents/Resources/skills/telluma/SKILL.md`），系统教授「先查模板 → 定叙事与布局 → 一卡一件事 → 9 色语义克制 → 校验与交付」工作流；
   - 设置窗口（`⌘,`）新增第 4 页签 **`Agent 接入`**，支持 **`Antigravity` · `Codex` · `通用 / 其他`** 三目标客户端与 **`全局` · `指定项目`** 范围切换：
     - Antigravity：全局合并写 `~/.gemini/config/mcp_config.json` + `~/.gemini/config/skills/telluma/SKILL.md`；项目级打包写入 `<项目>/.agents/plugins/telluma/`（`plugin.json` + `mcp_config.json` + `skills/telluma/SKILL.md`）；
     - Codex：全局/项目级安全合并写入 `config.toml`（保留原有注释与其他配置）与 `.agents/skills/telluma/SKILL.md`；
     - 通用 / 其他（DeepSeek Harness / Claude Code / Cursor 等）：项目级一键写入 `.mcp.json` + `.agents/skills/telluma/SKILL.md`，支持 `JSON` / `TOML` / `启动命令` 切换复制，并提供「复制给 Agent 自动配置」通用指令。

### Phase 10：中英双语国际化（✅ 已完成）
1. **纯逻辑编译期类型安全 i18n 模块（[src/i18n.rs](../src/i18n.rs)，零 GPUI 依赖）**：
   - 定义 `LanguagePreference`（`System` 默认 / `Zh` / `En`，兼容旧 `settings.json`）与运行期 `Lang`（`Zh` / `En`）；
   - 中文文案完整保留现有表达，英文文案遵循 macOS HIG 与创意工具原生习惯重写（含英文单复数与按钮宽度适配）。
2. **系统语言检测与全局零重启热切换（[src/platform/mac.rs](../src/platform/mac.rs)、[src/ui/app_state.rs](../src/ui/app_state.rs)、[src/ui/settings_window.rs](../src/ui/settings_window.rs)）**：
   - macOS 通过 `NSLocale.preferredLanguages()` 自动检测系统首选语言（并在 `Info.plist.template` 声明 `CFBundleLocalizations`）；
   - 设置窗口「通用」页签新增 3 档分段语言开关（`跟随系统 / System` · `简体中文` · `English`），切换后即时刷新顶部原生菜单栏、欢迎页、设置页（含标题栏与输入框 placeholder）、所有已打开画布窗口、空图片卡纹理缓存与未命名标题。
3. **双语交互式使用指南与离线 HTML 导出（[src/model/sample.rs](../src/model/sample.rs)、[src/engine/export_html.rs](../src/engine/export_html.rs)）**：
   - 新增 `guide_board_for(lang)`，英文界面打开「User Guide」直接进入地道英文交互式使用指南画布；
   - 单文件 HTML 导出自动跟随当前应用语言设置 `<html lang>`、默认标题、空图片占位、空画布提示与底部 HUD 提示。

### Phase 11：全局统一深色模式与「首页 / Home」闭环交互优化（✅ 已完成）
1. **全局统一外观模型与原生窗口同步（[src/model/types.rs](../src/model/types.rs)、[src/model/settings.rs](../src/model/settings.rs)、[src/ui/app_state.rs](../src/ui/app_state.rs)）**：
   - 确立「应用界面与画布模板同步切换、不拆双层混搭」原则：新增 `AppearancePreference`（`System` 默认 / `Light` / `Dark`）与运行期 `ThemeMode`，直接复用 GPUI 原生 `set_window_appearance` / `observe_window_appearance` 同步 macOS 窗口标题栏、系统面板与系统深浅色实时切换；`.telluma` 格式保持零变动，所有历史画布打开即自动跟随当前外观。
2. **中性深色界面 + 米黄模板暖炭黑同度量深色面（[src/theme/ui.rs](../src/theme/ui.rs)、[src/theme/template.rs](../src/theme/template.rs)、[src/ui/card_cache.rs](../src/ui/card_cache.rs)、[src/ui/canvas.rs](../src/ui/canvas.rs)、[src/ui/settings_window.rs](../src/ui/settings_window.rs)、[src/ui/welcome.rs](../src/ui/welcome.rs)）**：
   - 激活「设置 › 通用 › 外观」3 档热切换分段，并在编辑态画布右上角加入克制的太阳/月亮一键切换按钮（播放态自动隐藏）；
   - 新增 `Template::resolve(id, mode)` 与暖炭黑深色面 `beige_dark()`（100% 锁定原有排版度量与 9 槽位 ID 零排版漂移，`dark` 对比槽位自动反转为亮米纸卡）；`CanvasView::ensure_caches` 跟踪 `last_theme_mode` 在切换瞬间自动驱逐旧 GPU 纹理并全量重烘；单文件 HTML 导出（[export_html.rs](../src/engine/export_html.rs)）默认按浏览者系统 `prefers-color-scheme` 与嵌入宿主网页自动适配（同源 iframe 自动侦测 `class`/`data-theme`/`color-scheme` 并实时同步，跨源支持 `?theme=` 与 `postMessage`），底部 HUD 内置太阳/月亮一键实时切换按钮。
3. **「首页 / Home」命名与关闭画布自动回首页闭环（[src/ui/app_state.rs](../src/ui/app_state.rs)、[src/i18n.rs](../src/i18n.rs)）**：
   - 将「欢迎窗口 / Welcome」更名为更直观的 **`首页` / `Home`**，移出 `Telluma` 应用菜单，归位至 `窗口 › 首页`（`⇧⌘H`）并同步进 `⌘/` 快捷键总览；
   - 关闭最后一个画布窗口（点击红点或 `⌘W`）时自动平滑回到「首页」，多画布并开或直接退出（`⌘Q`）时不打扰。

### Phase 12：步骤自定义命名、父级章节分组与模板化顶部章节进度条（✅ 已完成）
1. **纯逻辑数据模型与原子操作（[src/model/board.rs](../src/model/board.rs)、[src/engine/ops.rs](../src/engine/ops.rs)、[src/engine/camera.rs](../src/engine/camera.rs)、[src/engine/player.rs](../src/engine/player.rs)）**：
   - 为 `Board` 新增向后兼容的可选字段 `step_names`、`chapters: Vec<Chapter>` 与 `show_progress: bool`（旧 `.telluma` 无痛兼容打开）；
   - 新增 `Board::playback_progress` / `has_visible_progress`，严格遵循「以有效章节为准、零隐式猜测」规则（未建章节或关闭开关时不显示）；
   - `BoardStore` 全量同步步骤增删、合并、拆分、跨章节拖拽、整章整体拖拽移动、重命名与撤销/重做，并新增 `PLAY_PROGRESS_TOP_INSET`（`42px`）保证聚焦镜头顶部留白不撞条。
2. **播放顺序面板升级与模板化顶部进度条（[src/ui/order_panel.rs](../src/ui/order_panel.rs)、[src/ui/play_hud.rs](../src/ui/play_hud.rs)、[src/ui/play_anim.rs](../src/ui/play_anim.rs)、[src/theme/template.rs](../src/theme/template.rs)、[src/ui/canvas.rs](../src/ui/canvas.rs)）**：
   - 播放顺序面板支持双击或悬停浮现的统一浅灰编辑图标原地自定义步骤名（仅服务于编辑态，不重复刷屏到画布）、顶部 `+ 章节` 创建父级章节标题行（同章步骤紧凑收纳于一根连续左引导线内、删章节不删步骤、支持拖步骤跨章与整章整体拖拽重排），并将「顶部章节进度」单画布开关轻置面板底部单行 Footer；
   - 在 `Template` 新增 `ProgressBarTheme`（米黄浅色 + 暖炭深色双套低饱和配色），播放态顶部渲染无底框极简按章分段细线（`450ms` 平滑推进）+ 左上角小圆点与当前章节名，无右侧页码数字；当画布存在有效章节时，播放态底部自动隐藏 HUD 同步提供极简分段进度切换图标。
3. **离线 HTML 导出、MCP 服务、Skill 与双语使用指南全链路同步（[src/engine/export_html.rs](../src/engine/export_html.rs)、[src/mcp.rs](../src/mcp.rs)、[skills/telluma/SKILL.md](../skills/telluma/SKILL.md)、[src/model/sample.rs](../src/model/sample.rs)）**：
   - 单文件离线 HTML 导出弹窗保持零新增勾选，初始显隐默认跟随画布 `show_progress`，有章节时底部自动隐藏 HUD 同步提供同款一键显隐图标，1:1 复刻模板浅/深色样式与安全留白（含手机刘海 `safe-area-inset-top`），并附带悬停浮现章节名 + 点击直达跳章的隐形交互；
   - 内置 MCP 的 `create_board` / `edit_board` / `inspect_board` 与配套 `SKILL.md` 同步支持 `step_names`、`chapters` 与 `show_progress`；
   - 更新内置中英文「使用指南 / User Guide」画布（`guide_board_for`），补充播放顺序与章节进度说明并直接启用 4 个章节 + 顶部进度条供开箱体验。

### Phase 13：工程瘦身、MCP 协作加固与 5 色语义分组框（✅ 已完成）
1. **全仓 6 个超大文件无损模块化拆分（全仓 `.rs` 文件均 < 1,800 行，0 warnings）**：
   - `src/ui/canvas.rs`（7,053 行）→ `src/ui/canvas/{mod, render, input, playback, inline, persistence, chrome, overlays}.rs`；
   - `src/engine/export_html.rs`（4,645 行）→ `src/engine/export_html/{mod.rs, player.css, player.js}`（`include_str!` 引入）；
   - `src/mcp.rs`（2,717 行）→ `src/mcp/{mod, installer, schema, tools, measure}.rs`；
   - `src/ui/settings_window.rs`（2,719 行）→ `src/ui/settings_window/{mod, general_playback, signature_tab, agent_tab}.rs`；
   - `src/engine/editor.rs`（2,289 行）→ `src/engine/editor/{mod, hit_test, snap, factory}.rs`；
   - `src/i18n.rs`（2,811 行）→ `src/i18n/{mod, menu, settings, canvas}.rs`。
2. **多格式图片宽高探测统一与 MCP 测高修复（[src/engine/storage.rs](../src/engine/storage.rs)、[src/mcp/tools.rs](../src/mcp/tools.rs)、[src/mcp/measure.rs](../src/mcp/measure.rs)）**：
   - 抽离零依赖纯逻辑 `sniff_image_dimensions`（支持 PNG / GIF / JPEG / WebP VP8/VP8L/VP8X / BMP）与 `AssetStore::image_dimensions()`，修复 MCP 在非 PNG 图片及 `edit_board` / `relayout_board` / `export_html` 中的图片高度测算盲区。
3. **外部修改实时热重载与防静默覆盖（[src/engine/storage.rs](../src/engine/storage.rs)、[src/engine/ops.rs](../src/engine/ops.rs)、[src/ui/canvas/persistence.rs](../src/ui/canvas/persistence.rs)、[src/ui/app_state.rs](../src/ui/app_state.rs)）**：
   - 新增 `DiskFileFingerprint`、`DocumentSession::check_external_change` 与 `BoardStore::replace_board_undoable`；
   - 当 MCP 等外部进程修改已打开的 `.telluma` 并触发 `open_in_telluma` 或窗口切回前台时：本地无未保存修改则自动热重载最新画布与图片资源（合并保留旧资源使 `⌘Z` 可一键回退）；本地有未保存修改时暂停后台自动保存并提示用户按 `⌘S` 手动确认覆盖。
4. **5 色语义同源分组框（[src/model/board.rs](../src/model/board.rs)、[src/theme/template.rs](../src/theme/template.rs)、[src/ui/edit_chrome.rs](../src/ui/edit_chrome.rs)、[src/ui/node.rs](../src/ui/node.rs)、[src/ui/thumbnail.rs](../src/ui/thumbnail.rs)、[src/engine/export_html/](../src/engine/export_html/)、[src/mcp/](../src/mcp/)、[skills/telluma/SKILL.md](../skills/telluma/SKILL.md)）**：
   - `FreeContent::Frame` 新增向后兼容可选字段 `style: StyleId`（默认 `"default"` 序列化省略），在 `Template` 定义 5 套极低饱和同源分区色（默认暖米 `default` + 绿 `sage` / 蓝 `sky` / 红 `rose` / 紫 `lavender`，浅/深双色全适配，作为通透背景层绝不与卡片抢视觉）；
   - 单选分组框弹出极简 5 色点小浮条（支持 `⌘Z` 撤销），全链路同步桌面渲染、首页缩略图、离线 HTML 导出（浅/深 CSS）及 MCP `list_templates` / `create_board` / `edit_board` / `inspect_board` 与 Skill。
5. **Markdown 链接排版与编辑打磨（[src/engine/highlight.rs](../src/engine/highlight.rs)、[src/platform/mac.rs](../src/platform/mac.rs)、[src/ui/card_cache.rs](../src/ui/card_cache.rs)、[src/ui/text_field.rs](../src/ui/text_field.rs)）**：
   - 裸网址自动提炼为紧凑胶囊徽章、带标签链接配轻巧外链箭头，并支持选中文字直接 `⌘V` 粘贴 URL 自动包装为 `[文字](url)`。
6. **画布内复制、复刻与 `⌥+拖拽` 克隆（[src/engine/ops.rs](../src/engine/ops.rs)、[src/engine/storage.rs](../src/engine/storage.rs)、[src/ui/canvas/persistence.rs](../src/ui/canvas/persistence.rs)、[src/ui/canvas/input.rs](../src/ui/canvas/input.rs)、[src/ui/canvas/chrome.rs](../src/ui/canvas/chrome.rs)、[src/ui/app_state.rs](../src/ui/app_state.rs)）**：
   - 新增纯逻辑 `BoardClipboardPayload`、`BoardStore::duplicate_selection` 与 `BoardStore::paste_clipboard_payload`，完整保留样式/尺寸/内部连线/锁定组（新 `group_id`）及 Base64 内嵌图片资源，并将新步骤自动插入原卡片所在步骤的紧邻下一步（自动顺延后续章节与步骤名、单步 `⌘Z` 可撤销）；
   - 接入 `⌘C` / `⌘V`（基于 GPUI 剪贴板 `metadata`，支持跨画布复制且与外部智能粘贴零冲突）、`⌘D` 复刻、`⌥+拖拽` 拖出副本、原生编辑菜单、右键菜单与 `⌘/` 快捷键总览。
7. **分组框整面点击选中与拖动（[src/engine/editor/hit_test.rs](../src/engine/editor/hit_test.rs)）**：
   - 将 `hit_test_frame` 改为命中整块分组框区域（含标题胶囊与柔和外缘容差），同时保持卡片、连线与前景自由元素优先命中，并在嵌套分组框场景下优先选中面积更小的内层框；点分组框内部留白即可直接选中并拖动（锁定组整体联动）。
8. **多选「连线 / 合步」双向激活态与一键取消（[src/engine/ops.rs](../src/engine/ops.rs)、[src/ui/edit_chrome.rs](../src/ui/edit_chrome.rs)、[src/ui/canvas/input.rs](../src/ui/canvas/input.rs)、[src/ui/canvas/chrome.rs](../src/ui/canvas/chrome.rs)、[src/i18n/canvas.rs](../src/i18n/canvas.rs)）**：
   - 新增纯逻辑判定 `are_nodes_in_same_step` / `are_nodes_connected_chain` 与可撤销操作 `BoardStore::disconnect_between_nodes` / `BoardStore::unmerge_nodes_to_separate_steps`；
   - 选中 2 张及以上卡片时，若卡片已全部处于同一步或已连成链路，浮动工具栏对应 `合步 G` / `连线 L` 胶囊以强调色高亮呈现；再次点击按钮、按快捷键 `G`/`L` 或经右键菜单（文案动态切为「取消合步」/「取消连线」）即可一键拆分步骤或断开所选卡片间连线（单步 `⌘Z` 可撤销）。
9. **内置 MCP 服务端与 `SKILL.md` 同步升级（[src/mcp/](../src/mcp/)、[skills/telluma/SKILL.md](../skills/telluma/SKILL.md)）**：
   - 修复 `edit_board.set_steps` 误过滤重访步骤的 Bug（与 `create_board` 一致保留跨步骤重访聚焦）；
   - 新增 `inspect_board(include_full_content: true)` 全量正文/代码/锚点/编组读取、`edit_board` 的 `update_frees` / `update_edges` / `update_nodes.image_path` 换图、`create_board` 与 `edit_board` 的 `lock_groups` / `unlock_items`（自动清理孤立单成员组）、`export_html(theme_mode: "auto" | "light" | "dark")` 及动态 `frame` 样式枚举；
   - 同步升级 `skills/telluma/SKILL.md`：补全重访步骤、5 色语义分组框、热重载迭代工作流与裸链接胶囊说明，并上线首批「去 AI 味」规则（取消强制 5 段式与单调 `眉标+标题+3-4要点` 克隆，鼓励卡片节奏变化、禁用 `**关键词**：长说明` 模板与空洞行话）。

---

### 后续演进路线（已确认分步计划：A → B → C → D）

> 以下路线与取舍均已与用户对齐确认，按 **阶段 A → B → C → D** 逐个小步实现，每步保持 0 warnings、单测全绿并实测验收后再进入下一步。

- **阶段 A — 桌面播放态追平离线 HTML（✅ 已完成）**
  - [x] **Step A1 — 桌面播放态自由缩放/平移与一键归位**：放开播放模式下的滚轮/双指捏合缩放、左键/双指拖拽平移、`+`/`-`/`0`、双击空白与点击右下角缩放比丝滑归位（自由漫游期间仍不剧透未播内容，翻页/`Esc` 自动回正），与离线 HTML 1:1 对齐。
  - [x] **Step A2 — 桌面顶部章节条交互与长画布 HUD 收敛**：顶部章节进度条支持悬停浮现章节名提示、点击直达跳章；底部 HUD 超过 24 步自动切换为紧凑进度胶囊（桌面端与离线 HTML 同步），防止窄窗溢出。
- **阶段 B — 编辑态高频顺手操作（✅ 已完成）**
  - [x] **Step B1 — `Shift + 拖空白` 叠加交叉框选**：左键拖空白保持平移不变，`Shift + 拖空白` 拉出半透明选框，采用「保留原选中 + 碰到元素边缘即选中」规则（背景分组框仅碰边框/标题或包住整框才选中，避免在框内选卡误拖大框；自动展开锁定组）。
  - [x] **Step B2 — `⌘F` 轻悬浮画布搜索（编辑态专属）**：顶部居中轻量搜索条，实时匹配卡片正文/标题/代码/自由标签/分组框/连线标签并按播放顺序排布，显示命中计数，`⏎` / `⇧⏎` 与左右箭头依次飞镜聚焦并选中，`Esc` 关闭；同步加入原生「编辑 › 查找…」菜单与 `⌘/` 快捷键总览。
- **阶段 C — 演讲者视图与提词闭环（单屏录屏 + 双屏投影 + 离线 HTML，✅ 已完成）**
  - [x] **Step C1 — 讲稿数据模型、底部悬浮讲稿栏（方案一）与 MCP 同步**：`Board` 新增向后兼容 `step_notes: Vec<String>`，`BoardStore` 随步骤重排/合并/拆分/跨章/复访/撤销自动维护；实现编辑态默认隐藏的底部可收起悬浮讲稿栏（`⌥⌘N`、`⌥⌘[`/`⌥⌘]` 切步飞镜、单步撤销、镜头自动避让底栏）与播放顺序面板步骤小图标/计数底栏双向联动；MCP `create_board` / `edit_board` / `inspect_board` 与 `SKILL.md` 全链路同步。
  - [x] **Step C2 — 桌面独立演讲者窗口（`PresenterWindow`）**：接入 macOS 原生 `NSWindowSharingNone`（录屏隐身）+ 置顶悬浮（`NSFloatingWindowLevel` + `FullScreenAuxiliary`），与主播放窗实时双向同步（主窗取消 `inactive_frame_interval` 限频保持 120 FPS 满帧）；单屏默认以极矮贴顶「紧凑提词条（悬停显控、可自由拖动）」打开，多屏自动在副屏以「完整演讲者视图（GPU 1:1 实时当前/下一步 16:9 预览 + 大字讲稿 + 章节/步数 + 计时器）」打开，顶栏一键切换形态；支持播放态 `P` / 底栏 HUD 图标 / `播放 › 显示/隐藏演讲者视图`（`⇧⌘P`）呼出，及「设置 › 播放」可选开关「画布有讲稿时进入播放自动打开演讲者视图」。
  - [x] **Step C3 — 离线 HTML 导出双屏演讲者视图**：有讲稿时导出弹窗条件显示 `包含演讲讲稿` 开关（关掉时 0 字节讲稿数据流出、保护分享隐私；MCP `export_html.include_notes` 同步支持且默认 `false`）；离线 `.html` 支持按 `P` 或点底栏图标通过 `window.open('#presenter')` + `postMessage`（100% 兼容本地 `file://` 双击运行）弹出浏览器双屏演讲者窗口（含实时当前/下一步缩略预览、大字可滚讲稿、计时器、字号调节与深浅色/翻页双向同步）。
- **阶段 D — 原子卡片变体 / 小组件、同构多模板与 MCP 进阶打磨**
  - [x] **Step D1a-1 — 现有卡片形态变体、微倾角与多选组复访（✅ 已完成）**：
    - `Text` 卡新增向后兼容 `surface: CardSurface`（`Solid` / `Outline` / `Plain` 无框裸排且播放态无框环 / `Callout` 左竖线结论条）与 `align: TextAlign`（`Left` / `Center`）；
    - `Image` 卡新增 `frame: ImageFrame`（`None` / `Window` 极简 macOS 三圆点窗口顶栏 / `Polaroid` 拍立得宽底相纸风）；
    - 全卡片支持浮动工具栏一键微倾角循环（`0° → -2.5° → +2.5° → 0°`），倾斜图片卡通过 `DrawOp::Image` + CoreGraphics 原生烘焙，确保照片与相框一体清晰旋转；
    - 多选卡片右键新增「再次聚焦选中组（加到末尾）」，无需强绑分组框即可实现局部组全景拉远；全链路同步桌面渲染、行内编辑、缩略图、离线 HTML 导出（浅/深双色 1:1）及 MCP / Skill。
  - [x] **Step D1a-2 — 3 种桌面原子小组件（`Stat` / `Bar` / `Stamp`）、真实画布高清封面与全工具栏悬停提示（✅ 已完成）**：
    - 新增 `Stat`（指标大字卡：`label` 眉标 + 自适应字号 `value` 核心大数 + `note` 简短脚注）、`Bar`（极简对比条：`title` + `Vec<BarItem>` 比例胶囊条自动归一化与领跑项高亮，行内编辑直接书写 `名称: 数值` 自然行）与 `Stamp`（微倾角胶囊印章贴纸，默认 `-4°` 与 `accent` 配色）；左侧工具条卡组底部新增 `+` 轻弹层收纳三类小组件，天然参与连线、合步、复访与锁定，浮动工具栏复用简洁 9 色 + 微倾角 + 从此播放，全链路同步桌面渲染、行内编辑、高清缩略图、离线 HTML（浅/深 1:1）、MCP 与 Skill；
    - 升级 `thumbnail.rs` 为**真实画布 Retina 封面渲染器**（直接复用 `card_cache::plan_card_ops` + 代码高亮 + 真实内嵌图片 + 分组框/连线/箭头/自由元素，长画布自动聚焦开篇步骤保清晰可读），`.telluma` 内嵌 `1200×750` 纯净真实画布封面 PNG（可直接提取作为产品宣传封面）并同步驱动欢迎页缩略图；
    - 新增 `src/ui/tooltip.rs`（直接基于 GPUI 原生 500ms 滞留 `.tooltip(...)` 零手写定时器），为左侧工具条、选中浮动工具栏、顶栏编辑控件与播放态底栏 HUD 全量补齐按使用场景润色的地道中英双语悬停提示与快捷键标注。
  - [x] **Step D1b — 新增第 2~3 套同构画布模板 + 单画布热切换（✅ 已完成）**：
    - 在 `TemplateId` 与 `src/theme/presets.rs` 新增 2 套与 `Beige`（暖米纸张）100% 同构的浅/深双色视觉模板：**`Slate`（工程岩灰）**（冷灰白 `#F4F6F9` / Linear 午夜暗 `#0D1117`、钴蓝强调、利落 `8/10/4px` 圆角）与 **`Editorial`（画报墨白）**（瑞士画报纯白 `#FAFAFA` / 曜石黑 `#0A0A0B`、墨黑/银灰细线框与连线、朱红强调、锐利 `3/2px` 微圆角）；三套模板严格锁定字号、内边距与 9+5 配色槽位 ID（单测校验零排版漂移），所有 D1a 卡片表面、小组件与图片相框自动继承对应气质；
    - 编辑态右上角深浅色切换按钮左侧新增极简调色盘按钮，点击向下展开仅含 **3 颗双色对角切分小圆点**的轻胶囊（当前模板高亮描边，500ms 悬停显示极简风格名 `暖米纸张`/`工程岩灰`/`画报墨白` / `Warm Paper`/`Slate`/`Editorial`），同步接入 `显示 › 画布模板` 原生菜单、`BoardStore::set_template`（单步 `⌘Z` 可撤销）与 `ensure_caches` 实时换肤（含 MCP 热重载与首页/封面缩略图同步）；
    - 全链路同步离线 HTML 导出（`<html data-template="...">`、`player.css` 完整浅/深色表与圆角、`player.js` 模板感知连线色）、MCP（`list_templates` 动态输出全部 3 套模板、`create_board` / `edit_board.template` 热切换与 `inspect_board` 真实回显）及 `skills/telluma/SKILL.md`。
  - [x] **Step D2 — MCP 离屏视觉自检（`render_preview`）与多风格模块化 Skill 架构（✅ 已完成）**：
    - 扩展 [thumbnail.rs](../src/ui/thumbnail.rs) 新增 `render_board_preview_png`（`PreviewMode::Overview` 完整全图 16:10、`PreviewMode::Step` 真实 `PlayerState::target_camera` 16:9 播放视角与未播卡片隐藏/高亮连线），MCP 升级为 9 工具并新增 **`render_preview`**（返回标准 MCP `image/png` 多模态块供 Agent 肉眼自检，支持 `light`/`dark`、`width: 640..=2560` 及可选 `output_path` 原子落盘导出高清 PNG）；
    - 将 `skills/telluma/` 重构为「薄核心 `SKILL.md`（按主题默认直出路由 + `render_preview` 视觉自检流程）+ `references/styles/{storytelling,tech-arch,editorial-manifesto,README}.md` 按需风格配方」；升级 `installer.rs`（`TELLUMA_SKILL_FILES`）支持整目录原子安装与通用引导指令打包，**升级时自动保留用户在 `references/styles/` 下新增的自定义风格 `.md` 文件**（反 AI 味专项规则按用户决策暂不加入）。
- **远期保留项**
  - Apple Developer ID 正式签名与公证（`scripts/package-macos.sh` 已预留 `SIGN_IDENTITY` / `NOTARY_PROFILE`）；
  - Windows 平台适配（在 `src/platform/win/{renderer,shell}.rs` 对接 Direct2D/DirectWrite 与 Win32 壳层即可复用全部 `platform/{common,icon}`、`model/`、`engine/`、`ui/`、`mcp/`）。

---

## 6. 给新对话的接续指引

1. 开工前先读 [AGENTS.md](../AGENTS.md)、[CLAUDE.md](../CLAUDE.md) 和本文档；写 Phase 5/6 对应功能前，再精读对应规格文档（`docs/data-model.md`、`docs/app-shell.md`、`docs/macos-and-gpui.md`）。
2. 查 GPUI API 请直接看本地锁定版本源码：`~/.cargo/git/checkouts/zed-*/b525067/crates/gpui/`。
3. 保持小步推进：每完成一个小步骤运行 `cargo build && cargo test --lib`（确保 **0 warnings** 且全部测试通过），然后请用户 `cargo run` 实测确认再继续。
