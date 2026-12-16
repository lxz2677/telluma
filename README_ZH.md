# Telluma

**专为 macOS 打造的无限画布演示与叙事工具 —— 基于 Rust 与 GPUI 构建。**

[English](README.md) | 简体中文

[![Release](https://img.shields.io/github/v/release/lxz2677/telluma?display_name=tag)](https://github.com/lxz2677/telluma/releases/latest)
[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/macOS-Apple%20Silicon-black.svg)](#下载与安装)

Telluma 面向科技/AI 视频创作者、工程师与讲师，核心理念是「把一件事讲清楚」：把文字卡片、图片、代码块、便签与小组件摆在无限画布上并用箭头连接，录屏或演讲时按键逐个揭示，镜头以 120 FPS 丝滑飞向当前要点。

---

## 核心特性

- **编辑与播放合一的 120 FPS 无限画布**
  - 基于 macOS CoreText/CoreGraphics Retina 离屏烘焙与 GPU 硬件缩放，所见即所得。
  - 支持逐步揭示、步骤复访、顶部章节进度条、短按/长按 `F` 全景浏览与跳转，以及播放态自由缩放漫游。
- **高表达力编辑与多套同构主题**
  - 无框实时 Markdown 编辑（多级标题、嵌套列表、任务清单、表格、荧光高亮、可点击链接）与 Tree-sitter 代码高亮（Python / TypeScript / JavaScript / Rust / Shell / JSON）。
  - 内置 3 套浅/深双色同构模板（**暖米纸张** / **工程岩灰** / **画报墨白**）随时一键切换不丢排版；提供 9 色纸感色板、多种卡片形态（实底 / 细线框 / 无框 / 重点条）、图片外框（窗口 / 拍立得）与原子小组件（指标大字 / 比例条 / 印章）。
  - 支持智能对齐与等距吸附线、锁定成组（`⌘G`）、多选对齐分布、可收起播放顺序面板（`⌘\`）、画布搜索（`⌘F`）与智能粘贴（`⌘V`）。
- **录屏隐身演讲者视图与讲稿提词器**
  - 每步支持独立演讲讲稿（`⌥⌘N`），搭配开启 `NSWindowSharingNone`（对录屏软件完全隐身）的独立演讲者窗口。
  - 一键切换半透明磨砂 **紧凑提词条**（支持可调速自动滚动，适合单屏录屏）与 **完整演讲者控制台**（当前/下一步双画面预览 + 大字讲稿，适合外接投影/双屏演讲）。
- **单文件离线 HTML 演示导出**
  - 一键导出（`⇧⌘E`）零外部依赖的单文件离线 `.html`，1:1 还原客户端飞镜播放动画、双屏演讲者同步（`#presenter`）以及桌面/移动端触屏手势。
- **内置 MCP 服务与 AI Agent 创作生态**
  - 单一二进制直接通过 `Telluma --mcp` 启动标准 stdio JSON-RPC 2.0 MCP 服务，暴露 9 个语义化工具，包含二维防重叠自动布局（`story_map`、`chapter_map`、`radial`）与离屏真实画布预览 `render_preview`。
  - 配套多风格创作 Skill 已独立托管并通过 [`skills.sh`](https://skills.sh/lxz2677/telluma-skills/telluma) 分发。
- **开放单文件格式与原生 macOS 体验**
  - `.telluma` 为标准单文件 ZIP 容器（含 `manifest.json`、`document.json`、`thumbnail.png` 与去重 `assets/`）。
  - 支持原生菜单栏、系统强调色实时跟随、最大 16:9 录屏窗口（`⌥⌘R`）、中英双语热切换，以及直接对接 GitHub Releases 的 Ed25519 签名应用内自动更新。

---

## 下载与安装

1. 前往 [GitHub Releases](https://github.com/lxz2677/telluma/releases/latest) 下载最新的 **`Telluma-*-arm64.dmg`**。
2. 打开 `.dmg`，将 **Telluma.app** 拖入 **应用程序（Applications）** 文件夹。
3. 当前官方构建使用免费 Ad-hoc 签名，若首次打开被 macOS 门禁拦截，在终端执行一次以下命令即可：

```bash
xattr -cr /Applications/Telluma.app
```

安装后可在应用内 **设置 › 通用 › 软件更新** 中自动接收来自 GitHub Releases 的签名更新包（自动校验 Ed25519 数字签名与 SHA-256）。

---

## 接入 AI Agent（MCP + Skill）

你可以让 Claude Code、Codex、Cursor、Antigravity 或任意支持 stdio MCP 的 Agent 直接创建、编辑、排版、预览并导出 Telluma 画布：

1. **配置 Telluma MCP**（也可直接在 Telluma 的 **设置 › Agent 接入** 中一键配置）：
   ```json
   {
     "mcpServers": {
       "telluma": {
         "command": "/Applications/Telluma.app/Contents/MacOS/Telluma",
         "args": ["--mcp"]
       }
     }
   }
   ```
2. **安装官方创作 Skill**（可选，推荐用于高质量二维画布分镜）：
   ```bash
   npx skills add lxz2677/telluma-skills -g
   ```

---

## 从源码编译

### 环境要求

- **macOS**（推荐 Apple Silicon），已安装 Xcode Command Line Tools（`xcode-select --install`）
- **Rust stable**（需 1.85+，项目使用 Rust `edition = "2024"`）

### 常用命令

```bash
git clone https://github.com/lxz2677/telluma.git
cd telluma

# 运行桌面应用（首次编译会拉取并编译 GPUI/Zed 依赖，耗时稍长）
cargo run

# 检查所有目标并运行单元测试
cargo check --all-targets
cargo test --lib

# 本地打包 macOS .app / .dmg / .zip 到 dist/
./scripts/package-macos.sh
```

---

## 项目架构

Telluma 严格分层，纯逻辑引擎与 GPUI 视图、系统平台层完全解耦：

```text
src/
  main.rs          应用入口、`--mcp` 无头分流、窗口与快捷键注册
  model/           纯数据结构、Markdown 解析、设置、示例与内置指南（零 GPUI 依赖）
  engine/          纯逻辑内核：镜头、几何连线、Tree-sitter 高亮、撤销栈/操作、
                   播放机、编辑态、演讲者逻辑、自动布局、ZIP 存储、HTML 导出、
                   签名自动更新（零 GPUI 依赖，配单元测试）
  theme/           应用界面 token 与多套同构浅/深画布模板
  i18n/            编译期类型安全中英双语模块（零 GPUI 依赖）
  mcp/             内置 stdio MCP 服务端（9 个工具）与多客户端配置辅助
  platform/        跨平台抽象门面 + macOS CoreText/CoreGraphics/AppKit 后端
  ui/              GPUI 视图层：画布、行内编辑器、顺序面板、演讲者窗、设置与首页
```

所有系统相关实现都收口在 `src/platform/` 下，业务层零 `target_os` 条件编译，便于未来扩展 Windows 与 Linux 平台后端。

---

## 参与贡献

欢迎提交 Issue、建议与 Pull Request！请先阅读 [CONTRIBUTING.md](CONTRIBUTING.md) 了解架构约定与提交流程。

---

## 开源协议

Telluma 基于 **GNU General Public License v3.0 or later**（`GPL-3.0-or-later`）开源，详见 [LICENSE](LICENSE)。
