# Changelog

所有值得注意的版本变更都记录在此文件中。发版流程会自动按版本号抓取本文件对应区块写入 `latest.json` 与 GitHub Release 说明。

格式约定：每个版本标题使用 `## [X.Y.Z] - YYYY-MM-DD`，内部分别用 `### 中文` 与 `### English` 两个小节撰写简洁的面向用户更新摘要（也兼容直接写单语列表）。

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
