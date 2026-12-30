# Changelog

所有值得注意的版本变更都记录在此文件中。发版流程会自动按版本号抓取本文件对应区块写入 `latest.json` 与 GitHub Release 说明。

格式约定：每个版本标题使用 `## [X.Y.Z] - YYYY-MM-DD`，内部分别用 `### 中文` 与 `### English` 两个小节撰写简洁的面向用户更新摘要（也兼容直接写单语列表）。

## [0.2.7] - 2026-12-30

### 中文
- 新增 macOS 原生「语音跟随提词器」（快捷键 `V`，默认开启）：基于系统 `SFSpeechRecognizer` 与 `AVAudioEngine`，零额外模型下载、不涨包体；内置中英双语拼音/模糊音对齐引擎，支持实时分段高亮、平滑阻尼滚动、念完尾句或直念下卡开头自动翻页（可开关）、自动识别跳回重说，以及单击任意行从该行重新跟读
- 全新「黑曜石暗黑提词条 HUD」：紧凑提词条改为零毛玻璃开销的纯黑曜石渐变底 + 冰白微光内边 + 上下文字渐隐遮罩 + 底部 `2px` 实时阅读进度细线，录屏不反光、4K 播放零卡顿；默认始终在当前演示画板屏幕顶部居中打开，不再跑到副屏
- 升级大字号与窄条操控体验：提词字号默认提升至 `26pt`、上限放开至 `64pt`；紧凑提词条默认瘦身至 `520 × 156`（最小 `360 × 108`），工具栏按宽度自适应折叠永不截断，支持在提词条任意区域按住拖走窗口并新增「重置大小与位置」按钮

### English
- Added native macOS **Voice-Follow Teleprompter** (shortcut `V`, enabled by default): powered by Apple's `SFSpeechRecognizer` and `AVAudioEngine` with zero bundled models; features a bilingual CJK Pinyin/fuzzy-phonetic alignment engine with live read/anchor highlighting, damped smooth scrolling, toggleable auto-advance at sentence end or next-card opening, automatic rewind on re-reads, and single-click any line to resume from there
- Redesigned Compact Prompter as an **Obsidian Dark HUD**: opaque obsidian surface with hairline rim lighting, top/bottom fade vignettes, and a 2px live reading progress bar for glare-free recording and zero 4K compositor blur overhead; now opens top-center on the active stage display across single- and multi-monitor setups
- Upgraded typography & compact ergonomics: bumped default prompter font size to `26pt` (up to `64pt`), trimmed Compact default footprint to `520 × 156` (down to `360 × 108`), made the hover toolbar responsive so controls never clip at narrow widths, enabled drag-anywhere window movement in the prompter body, and added a one-click reset size & position button

## [0.2.6] - 2026-12-26

### 中文
- 底层渲染引擎升级至官方独立发布的 `GPUI 0.3.0`（`gpui` / `gpui_platform` 正式脱离 Zed 主仓库并通过 crates.io 精确锁定），大幅精简依赖树并提升源码构建与长期维护稳定性
- 全面适配 GPUI 0.3.0 异步窗口创建机制，优化画布、欢迎、设置、更新日志与演讲者提词窗的打开、取消与防重复生命周期管理

### English
- Upgraded the rendering engine to the standalone `GPUI 0.3.0` release on crates.io (`gpui` / `gpui_platform`), removing all upstream Zed monorepo git dependencies for cleaner, faster builds and improved long-term stability
- Adapted Canvas, Welcome, Settings, Changelog, and Presenter windows to GPUI 0.3.0's asynchronous window creation lifecycle with clean cancellation and duplicate-open protection

## [0.2.5] - 2026-12-22

### 中文
- 新增视频卡片「倍速播放」：浮动工具栏一键切换 `1× / 1.25× / 1.5× / 2×`，编辑态原地预览、演示播放态与单文件离线 HTML 导出全面 1:1 同步，让网页操作与演示录屏节奏更利落
- 新增视频卡片「无损掐头去尾（Trim）」：点击浮动工具栏裁切按钮可在卡片下方展开极简双滑块裁切条，支持拖动起止点实时预览画面、播放头跟随、一键还原与单步 `⌘Z` 撤销；后台自动按裁切后 95% 末帧更新封面，不修改原视频文件且支持播放态首帧预取与离线 HTML 精确起止/循环
- 升级内置 MCP 服务端与创作节奏引导：`list_templates` 新增 `video_speeds`，`create_board` / `inspect_board` / `edit_board` 全面支持视频卡 `speed`、`trim_start_ms` 与 `trim_end_ms`，并在 `steps` 协议说明中补充「单步 10–20 秒 + 先逐卡推演、再多卡重访合框」的镜头节奏建议

### English
- Added **Video Card Playback Speed** presets: cycle `1× / 1.25× / 1.5× / 2×` from the floating toolbar with live in-place preview, native macOS `AVFoundation` playback rate control, and 1:1 offline HTML `playbackRate` export
- Added **Non-Destructive Video Trimming (Start / End)**: open a minimalist dual-handle trim bar below any video card with live frame scrubbing, playhead tracking, one-click reset, atomic `⌘Z` undo, background 95% trimmed end-frame poster refresh, trimmed start-frame pre-decode on step reveal, and exact single-file HTML start/end/loop playback
- Enhanced built-in MCP server & pacing guidance: exposed `video_speeds` in `list_templates`, added `speed`, `trim_start_ms`, and `trim_end_ms` across `create_board` / `inspect_board` / `edit_board`, and added concise 10–20s per-step and reveal-individually-then-revisit camera pacing guidance to `steps` schemas

## [0.2.4] - 2026-12-22

### 中文
- 修复 macOS 原生全屏下打开演讲者提词窗的问题：提词窗改用非激活原生面板（`NSPanel`）并在显示前配齐录屏隐身与防并入全屏标签属性，全屏录屏或演播时按 `P` 直接悬浮在当前画面上方，不再跳到新全屏页，同时消除首帧录屏闪现风险
- 修复提词窗打开后按 `P` 及翻页快捷键偶发失灵的问题：普通打开时不抢主画布焦点，同时初始化提词窗内部焦点，无论焦点留在主画布还是点进提词窗，`P`、方向键、`Space` 与 `Esc` 均可即时响应
- 新增硬件镜像投屏保护：通过 macOS 原生检测识别镜像投影状态——镜像屏下开始演示时暂不自动弹出提词窗以防现场泄露讲稿，手动按 `P` 打开时给出「镜像可见」琥珀色提醒且不误改录屏隐身配置，并随全屏切换与屏幕热插拔实时同步
- 优化离线导出 HTML 演讲者视图（`#presenter`）：在主页面或演讲者副窗中按 `P` 均可直接切换关闭副窗，并同步清除底部 HUD 高亮状态

### English
- Fixed Presenter View over macOS Native Fullscreen: opened Presenter as a non-activating `NSPanel` configured with screen-capture stealth, tabbing opt-out, and fullscreen-auxiliary flags before ordering front, so pressing `P` in fullscreen floats cleanly over the active presentation without jumping Spaces or risking a 1-frame capture flash
- Fixed `P` and playback shortcut responsiveness in Presenter View: opening Presenter no longer steals OS key focus from the main canvas while seeding internal focus inside Presenter so `P`, arrows, `Space`, and `Esc` always respond immediately
- Added hardware mirrored-display protection: detects mirrored projectors natively on macOS to suppress auto-opening Presenter on playback start, displays an honest amber **Mirrored** indicator when opened manually via `P` without mutating saved stealth settings, and stays live-synced across fullscreen transitions and display hot-plugs
- Improved exported offline HTML `#presenter` parity: pressing `P` in either the main stage or `#presenter` popup now toggles/closes the presenter window cleanly and syncs the HUD state

## [0.2.3] - 2026-12-18

### 中文
- 新增「播放态实时编辑讲稿」：在紧凑提词条与双屏完整演讲者视图中，均可通过双击讲稿区、点击顶栏铅笔图标、按 `E` 或在主播放窗按 `⌥⌘N` 原位编辑当前步讲稿，排练与改稿无需退出播放模式
- 流畅排练体验：编辑时自动暂停自动滚动并隔离翻页快捷键（完整支持中文 IME），支持 `⌥⌘[` / `⌥⌘]` 边切步边连续修改，`Esc` / `⌘⏎` 退出编辑而不退出播放；所有修改实时写入画板、自动保存并支持单步 `⌘Z` 撤销

### English
- Added **Live Speaker Notes Editing during Playback**: double-click the notes area, click the edit icon, press `E` in Presenter View (both Compact and Full modes), or press `⌥⌘N` from the main playback canvas to edit the current step's script without leaving Play Mode
- Rehearsal-friendly editing: pauses auto-scroll and isolates navigation keys while typing (with full native IME support), supports `⌥⌘[` / `⌥⌘]` to step and keep editing, exits editing cleanly on `Esc` / `⌘⏎` without leaving Play Mode, and syncs live to autosave with atomic `⌘Z` undo

## [0.2.2] - 2026-12-18

### 中文
- 优化编辑态视频卡交互：浮动工具栏上的播放按钮改为「原地预览/停止视频」，不再误触发整张画板进入播放模式（「从此播放」保留在右键菜单与 `⌥⌘⏎`）
- 修复多屏与悬浮提词条光标隐身问题：开启「播放时始终隐藏鼠标」后，光标仅在停留于未被遮挡的主播放画布内隐藏，移入另一块屏幕的演讲者窗口或悬浮提词条时立刻恢复可见
- 退出播放自动恢复演讲讲稿栏：在编辑态展开底部讲稿栏后按 `⌘⏎` 预览播放，按 `Esc` 返回编辑态时自动重新展开原讲稿栏，无需再次手动打开

### English
- Refined video card editing: replaced the floating toolbar play button on Video cards with an in-place video preview/stop toggle instead of jumping the entire board into Play Mode (Play from here remains in the context menu and `⌥⌘⏎`)
- Fixed multi-screen cursor hiding: with **Always hide mouse cursor in Play mode** enabled, the cursor now hides only while hovering the unobstructed main playback canvas and immediately reappears over Presenter View (both secondary-screen and floating Compact prompter)
- Restored Speaker Notes after previewing playback: if the bottom Speaker Notes bar was open in Edit mode before entering Play mode, exiting with `Esc` now automatically reopens it at the previous step

## [0.2.1] - 2026-12-17

### 中文
- 新增桌面端「9:16 竖屏录屏模式」：菜单新增 `显示 › 调整为最大 9:16`（快捷键 `⇧⌥⌘R`），按精确 `9×16` 整数像素居中缩放窗口；「设置 › 播放」升级为三档画幅开关（`关闭 · 16:9 横屏 · 9:16 竖屏`），自动兼容旧配置
- 竖屏专属聚焦镜头与离线 HTML 同步：检测到竖屏视口时自动将单卡铺满 86% 宽度并略微上移避开短视频底部字幕安全区；同时修复 16:9 ↔ 9:16 来回切换时的可逆缩放还原
- 全面适配窄窗与演讲者竖屏预览：窄屏下底部播放条自动切换紧凑胶囊并将缩放重置按钮上提防重叠；编辑态顺序面板、浮动工具栏、搜索条与讲稿栏自动避让不溢出；演讲者副窗在竖屏播放时自动切为 9:16 并排双预览
- 内置 MCP `render_preview` 新增 `aspect: "9:16"` 竖屏步态预览参数，方便 AI 创作竖屏画板时直接按手机视角视觉自检

### English
- Added desktop **9:16 Portrait Recording Mode**: new **View › Fit Window to 9:16** command (`⇧⌥⌘R`) sizing the content area to exact integer `9×16` multiples, plus a 3-way **Auto-fit window aspect on play** control (`Off · 16:9 · 9:16`) in **Settings › Playback** with seamless legacy config migration
- Portrait-aware playback camera & offline HTML sync: automatically fills 86% viewport width on single-card vertical steps with an elevated safe focal band clear of short-video captions, and makes `16:9 ↔ 9:16` viewport resizing cleanly reversible
- Narrow-window polish & portrait Presenter View: switches the bottom play HUD to a compact progress capsule with an elevated zoom reset pill below `720px`, keeps edit-mode panels, floating toolbars, search, and modals clear of overlaps in narrow portrait windows, and adapts Presenter View into side-by-side 9:16 live previews when recording vertically
- Added optional `aspect: "9:16"` support to MCP `render_preview` for exact vertical step inspection

## [0.2.0] - 2026-12-17

### 中文
- 新增原生「视频卡片」（macOS AVFoundation 硬件解码）：支持左侧 `+` 弹层新建与 Finder 拖入/粘贴 `.mp4/.mov/.m4v`，提供「无框融底 / 卡片 / 窗口」三档外框与「播完定格 / 循环」模式，导入自动抽 95% 末帧高清封面
- 演播与导出全打通：播放态支持 `R` 重播、`K` 暂停/继续、`M` 临时静音、底部自动隐藏 HUD 条件按钮与演讲者窗同步遥控，单文件离线 HTML 导出 1:1 复刻（兼容 Chrome / Firefox / Safari）
- 体验与性能打磨：重绘「结论卡（Callout）」为 100% 不透明哑光柔色卡片（去除左竖杠与播放态双框），自动保存与视频导入全面移至后台线程（零拷贝资产快照），播放进场预取第 0 帧消除末帧剧透
- 升级内置中英双语「使用指南」，内嵌单幕融底 Remotion 动效演示步骤；内置 MCP `list_templates` 新增 3 套模板浅/深色精确设计 Token 并全面支持视频卡读写与预览

### English
- Added native **Video Cards** powered by macOS AVFoundation hardware decoding: create via `+` menu or drag/paste `.mp4/.mov/.m4v`, choose **Seamless / Card / Window** frames and **Hold / Loop** playback with automatic 95% end-frame posters
- Full playback & offline export parity: control active video steps cleanly with `R` (replay), `K` (pause/resume), `M` (temporary mute), conditional bottom HUD controls, and Presenter View key forwarding, with 1:1 single-file offline HTML export (Chrome / Firefox / Safari compatible)
- Visual & performance polish: refined **Callout** cards into clean opaque matte tinted surfaces (no left bar or double focus ring), moved autosave and video import off the main thread with zero-copy asset snapshots, and pre-decoded frame 0 on step entry to prevent end-frame spoiler flashes
- Upgraded the built-in bilingual **User Guide** with an embedded single-beat Remotion motion clip, and enhanced MCP `list_templates` with exact Light/Dark template design tokens plus full video card support

## [0.1.7] - 2026-12-16

### 中文
- Telluma 正式以 GNU GPL-3.0 协议开源，所有正式安装包与应用内签名自动更新均直接通过 GitHub Releases 分发
- 优化软件更新体验：自动更新全面切换至 GitHub Releases 直连校验（Ed25519 + SHA-256），彻底移除公测前遗留的访问码配置，设置页与更新日志链接同步指向 GitHub Releases

### English
- Open-sourced Telluma under GNU GPL-3.0 (`GPL-3.0-or-later`), distributing all official installers and signed in-app updates directly via GitHub Releases
- Streamlined Software Updates: switched automatic updates to fetch Ed25519 + SHA-256 verified releases directly from GitHub Releases, removed legacy pre-beta access-key handling, and updated Settings and changelog links to point to GitHub Releases

## [0.1.6] - 2026-11-30

### 中文
- 大幅提升播放与缩放流畅度：放大清晰化改为后台异步渲染，播放切步与自由缩放全程不阻塞主线程，消除首次跳转到放大步骤时的轻微卡顿；新增播放首帧显存预热，在 4K 高刷屏（120Hz / 160Hz）下演示更丝滑
- 显著降低内存与显存占用：新增高清卡片纹理的自动 LRU 回收机制，并优化聚焦高亮框与放大态点阵背景绘制，大幅减少高分辨率下的 GPU 开销
- 优化演讲者视图性能：悬浮提词条改用更轻量的纯色面板以降低外接屏合成负担，完整演讲者视图缓存「当前 / 下一步」双画面预览，且非聚焦状态下讲稿自动滚动保持满帧流畅

### English
- Significantly smoother playback and zooming on 4K & high-refresh displays: moved high-zoom card sharpening to a background thread so step transitions and zooming never hitch on first visit, and added first-frame GPU texture prewarming for silky 120Hz / 160Hz presentations
- Substantially reduced memory and GPU usage: added automatic LRU eviction for high-zoom card textures, replaced heavy shadow-based focus rings with lightweight borders, and optimized zoomed dot-grid rendering to cut 4K overdraw
- Improved Presenter View performance: switched the floating Compact prompter to a lightweight opaque surface to avoid external-display compositing overhead, cached Current & Up Next miniature previews in Full mode, and kept unfocused notes auto-scrolling at full display refresh rate

## [0.1.5] - 2026-11-28

### 中文
- 悬浮提词条全面焕新：采用跟随当前浅/深主题的半透明磨砂玻璃质感，移除红绿灯并默认隐去顶部工具栏（鼠标移入浮层显控、移出自动隐藏），支持自由调节并记住窗口尺寸；完整演讲者视图同步升级为无红绿灯的一体化顶栏
- 演讲者视图新增讲稿自动滚动与速度切换（`0.5×`–`2.0×`，快捷键 `S`），悬停讲稿自动暂停、随时支持手动滚动、切步自动回顶，并修复顶栏双击误触发窗口缩放与工具提示缺失
- 显著优化首页与画板打开流畅度：首页缩略图改为异步加载与内存缓存（浅色模式直读高清封面），关闭画板返回首页不再卡顿；新增字体缓存并消除带图画板首帧重复排版，同时修复首页悬停最近项时中间分隔线轻微抖动
- 界面细节打磨：重构「设置 › 通用 › 支持与反馈」卡片排版，移除升级后「更新日志」弹窗中多余的副标题行

### English
- Redesigned the Presenter floating prompter with theme-matched frosted glass (Light & Dark), hid native traffic lights across both Compact and Full presenter views, auto-hid Compact controls until hover with zero layout shift, and persisted custom prompter window sizes
- Added auto-scroll with adjustable speeds (`0.5×`–`2.0×`, shortcut `S`) to Presenter speaker notes—pausing while hovering notes, keeping manual scrolling always available, resetting on step changes, and fixing titlebar double-click zoom glitches
- Sped up Home and board opening: moved Home thumbnail loading off the main thread with in-memory caching and fast HD cover decoding, cached CoreText fonts, eliminated duplicate first-frame layout on image boards, and fixed Home divider jitter when hovering recent items
- Polished UI details: refined the **Settings › General › Support & Feedback** card layout and removed redundant subtitle copy in the post-upgrade What's New dialog

## [0.1.4] - 2026-11-28

### 中文
- 全面开放免费公测：移除「设置 › 通用 › 软件更新」中的访问码输入框，开箱即可自动检查并接收签名更新
- 新增应用内「更新日志」独立小窗（支持「帮助 › 更新日志…」、设置页「更新日志」及首页版本号角标打开），升级后首次打开自动提示新版本变化
- 新增应用内反馈与支持入口：在「设置 › 通用」与顶部「帮助」菜单可直接发邮件至 `support@telluma.app` 或一键复制邮箱地址
- 优化「设置 › Agent 接入」中的 `skills.sh` 链接直达 Telluma Skill 详情页，并同步完善内置使用指南中的 MCP 与 Skill 说明

### English
- Opened Public Beta with key-free automatic updates: removed the access-key input from **Settings › General › Software Updates** so signed updates work out of the box
- Added an in-app **What's New** changelog window (via **Help › What's New…**, Settings, or the Welcome version badge) that automatically highlights changes once after an upgrade
- Added direct in-app feedback & support actions in **Settings › General** and the **Help** menu to email `support@telluma.app` or copy the address in one click
- Linked **Settings › AI Agents** directly to the Telluma Skill page on `skills.sh` and aligned built-in User Guide copy for MCP + Skill workflows

## [0.1.3] - 2026-11-26

### 中文
- Telluma 创作 Skill 彻底与客户端发版解耦，迁移至公开仓库并通过 `skills.sh`（`npx skills add lxz2677/telluma-skills`）独立分发，一键适配 DeepSeek Harness、Codex、Claude Code、Cursor、Antigravity 等客户端
- 精简「设置 › Agent 接入」页签：MCP 配置与 `skills.sh` 安装卡片清晰分层，通用自动配置指令瘦身为极简两步，支持 DeepSeek Harness 等任意外部 Agent 框架
- 修复设置窗口长说明文案不换行导致溢出卡片边框、遮挡右侧按钮的布局问题
- 同步更新设置页中的全部 9 个 MCP 工具说明（补齐 `render_preview`）、二维画布布局与单步构图说明，以及「通用」页签中的多模板说明

### English
- Decoupled the Telluma authoring Skill from desktop app releases via `skills.sh` (`npx skills add lxz2677/telluma-skills`), enabling independent style updates and one-command installs across DeepSeek Harness, Codex, Claude Code, Cursor, Antigravity, and more
- Streamlined **Settings › AI Agents**: separated MCP setup from the dedicated `skills.sh` Skill card and simplified the universal auto-setup prompt to two concise steps
- Fixed text-wrapping overflow across all Settings tabs where long descriptions could extend past card borders and push action buttons off-screen
- Updated Settings documentation to cover all 9 MCP tools (including `render_preview`), 2D canvas layouts & shot recipes, and live multi-template switching

## [0.1.2] - 2026-11-26

### 中文
- 新增两种二维无限画布自动布局模式：**`story_map`**（相对锚点 + 8 方位自由分支漫游，自动防重叠）与 **`chapter_map`**（按章节蛇形分区，全景天然贴合 16:9），告别单调横竖直线
- MCP 新增单步构图指令 `step_layouts`，支持 `hero_left`、`hero_right`、`hero_top`、`row`、`column`、`grid` 等 7 种镜头配方，打破“每步都是左图右文”的重复感
- 宽屏界面截图自动按原图比例匹配更舒展的默认宽度（如 16:9 截图默认 600px），不再被压成 50/50 呆板对半
- `inspect_board` 新增返回每张卡片实测高度 `h`，`relayout_board` 支持一键切换二维漫游与章节地图
- 同步升级内置 Telluma Agent Skill 与 3 套风格预设，强化二维空间分镜、镜头多样性与预览防雷同自检

### English
- Added two 2D infinite-canvas auto-layout modes: **`story_map`** (collision-free relative anchoring across 8 directions with automatic branching) and **`chapter_map`** (serpentine chapter territories that frame cleanly in 16:9 overview)
- Added per-step composition via `step_layouts` (`hero_left`, `hero_right`, `hero_top`, `row`, `column`, `grid`, and `auto`) to eliminate repetitive side-by-side image/text slides
- Widescreen UI screenshots now pick aspect-aware default widths automatically (e.g., 600px for 16:9 captures) for balanced visual hierarchy
- `inspect_board` now reports each card's real measured height `h`, and `relayout_board` supports one-click `story_map` / `chapter_map` reflow
- Upgraded the built-in Telluma Agent Skill and all 3 style presets with 2D spatial choreography, shot-variety rules, and anti-monotony preview checks

## [0.1.1] - 2026-11-25

### 中文
- 角落署名改为按 16:9 画幅等比自适应缩放，重标定「小 / 中 / 大」三档字号、图标与间距，大屏录屏成片更清晰均衡
- 强化署名名称与 `@账号` 的字重和对比度，自动适配全部 6 套浅/深模板，并在左上/右上角自动避让顶部章节条
- 播放态顶部章节进度条同步按 16:9 画幅等比缩放，标题与轨道在大屏录屏下更易读
- 卡片标题（H1 / H2 / H3）支持行内 Markdown 语法（行内代码、荧光高亮、加粗、斜体、删除线与可点击链接）
- 离线 HTML 导出 1:1 同步上述署名、章节条缩放与标题行内渲染

### English
- Creator signatures now scale proportionally with the 16:9 stage across all screen sizes, with recalibrated S / M / L sizes, spacing, and corner insets for crisp video recordings
- Improved signature typography weight, contrast, and theme color alignment across all 6 Light/Dark templates, plus automatic clearance below the top chapter bar
- Top chapter progress bar now scales proportionally with the 16:9 stage so chapter labels and tracks stay legible on high-resolution displays
- Card headings (H1 / H2 / H3) now render inline Markdown styling (inline code, highlights, bold, italic, strikethrough, and clickable links)
- Standalone offline HTML export stays 1:1 in sync for proportional overlays and inline heading Markdown

## [0.1.0] - 2026-11-25

### 中文
- 首个 Telluma 桌面版本（macOS Apple Silicon）
- 无限画布编辑与 120 FPS 丝滑飞镜播放、可收起播放顺序与章节进度条
- 演讲讲稿与录屏隐身独立演讲者视图（单屏提词条 / 双屏控制台）
- 3 套浅/深双色同构画布模板（暖米纸张 / 工程岩灰 / 画报墨白）、卡片变体与原子小组件
- 单文件离线播放模式 HTML 导出与内置 MCP 服务 + 多风格模块化 Skill
- 内置应用内自动更新器（Ed25519 签名校验 + 一键重启替换）

### English
- Initial Telluma desktop release for macOS Apple Silicon
- Infinite canvas editor with 120 FPS camera playback, play order panel, and chapter progress bar
- Speaker notes & screen-capture-stealth Presenter View (compact prompter & dual-screen console)
- 3 isomorphic Light/Dark canvas templates (Warm Paper / Slate / Editorial), card variants, and atomic widgets
- Standalone offline HTML player export plus built-in MCP server & modular multi-style Skill
- Built-in in-app auto-updater with Ed25519 signature verification and one-click restart install
