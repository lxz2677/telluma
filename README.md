# Telluma

**An infinite-canvas presentation and storytelling app for macOS — built with Rust and GPUI.**

English | [简体中文](README_ZH.md)

[![Release](https://img.shields.io/github/v/release/lxz2677/telluma?display_name=tag)](https://github.com/lxz2677/telluma/releases/latest)
[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/macOS-Apple%20Silicon-black.svg)](#download--install)

Telluma is designed for technical creators, engineers, and educators who explain complex ideas on screen. Arrange your key points—text cards, images, code blocks, sticky notes, and widgets—on an infinite canvas, connect them with arrows, and step through them live with silky-smooth GPU-accelerated camera motion that frames each idea as you speak.

---

## Features

- **Unified Infinite Canvas & Smooth Playback**
  - Edit and present on the exact same canvas with Retina CoreText/CoreGraphics card rendering and GPU-accelerated camera zoom.
  - Step-by-step reveal, step revisits, chapter progress bar, hold-`F` overview peek & jump, and free pan/zoom during playback.
- **Expressive Editing & Multi-Template Themes**
  - Borderless live Markdown editing (headings, nested lists, task checklists, tables, highlights, clickable links) and Tree-sitter syntax highlighting for Python, TypeScript, JavaScript, Rust, Shell, and JSON.
  - 3 isomorphic Light & Dark templates (**Warm Paper**, **Slate**, **Editorial**) switchable live without losing layout, 9-color palette, card surface variants (`Solid`, `Outline`, `Plain`, `Callout`), image frames (`Window`, `Polaroid`), and atomic widgets (`Stat`, `Bar`, `Stamp`).
  - Smart snapping & equal-spacing guides, locking groups (`⌘G`), multi-select alignment/distribution, play-order sidebar (`⌘\`), canvas search (`⌘F`), and smart clipboard paste (`⌘V`).
- **Screen-Capture-Stealth Presenter View**
  - Built-in per-step speaker notes (`⌥⌘N`) paired with an independent Presenter Window marked with macOS `NSWindowSharingNone` so it stays invisible to screen recorders.
  - Switch between a frosted-glass **Compact Prompter** (with adjustable auto-scroll for single-screen recording) and a **Full Presenter Console** (Current + Up Next live previews + large notes for dual-screen talks).
- **Standalone Offline HTML Export**
  - Export any board (`⇧⌘E`) to a zero-dependency, single-file offline `.html` presentation with 1:1 playback animations, presenter dual-screen sync (`#presenter`), and desktop/mobile touch gestures.
- **Built-in MCP Server & AI Agent Authoring**
  - The same desktop binary doubles as a headless stdio JSON-RPC 2.0 MCP server (`Telluma --mcp`) exposing 9 semantic tools—including 2D collision-free auto-layouts (`story_map`, `chapter_map`, `radial`) and offscreen `render_preview`.
  - Authoring Skills are decoupled and distributed via [`skills.sh`](https://skills.sh/lxz2677/telluma-skills/telluma).
- **Open File Format & Native macOS Polish**
  - `.telluma` boards are standard single-file ZIP archives (`manifest.json`, `document.json`, `thumbnail.png`, and deduplicated `assets/`).
  - Native macOS menu bar, system accent color tracking, max 16:9 recording window sizing (`⌥⌘R`), bilingual English / Chinese UI, and Ed25519-signed in-app updates directly from GitHub Releases.

---

## Download & Install

1. Download the latest **`Telluma-*-arm64.dmg`** from [GitHub Releases](https://github.com/lxz2677/telluma/releases/latest).
2. Open the `.dmg` and drag **Telluma.app** into **Applications**.
3. Official builds are currently ad-hoc signed. If macOS Gatekeeper blocks the first launch, run once in Terminal:

```bash
xattr -cr /Applications/Telluma.app
```

Installed copies can check and apply signed updates automatically via **Settings › General › Software Updates** (fetched directly from GitHub Releases and verified with Ed25519 + SHA-256).

---

## AI Agent Integration (MCP & Skill)

You can let AI coding agents (Claude Code, Codex, Cursor, Antigravity, or any stdio MCP client) create, inspect, lay out, preview, and export Telluma boards:

1. **Configure Telluma MCP** (or use one-click setup in **Settings › AI Agents** inside Telluma):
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
2. **Install the authoring Skill** (optional, recommended for rich 2D visual storytelling):
   ```bash
   npx skills add lxz2677/telluma-skills -g
   ```

---

## Build from Source

### Prerequisites

- **macOS** (Apple Silicon recommended) with Xcode Command Line Tools (`xcode-select --install`)
- **Rust stable** (1.85+ required for Rust `edition = "2024"`)

### Commands

```bash
git clone https://github.com/lxz2677/telluma.git
cd telluma

# Run the desktop app (first build compiles GPUI/Zed dependencies and may take a few minutes)
cargo run

# Type-check all targets & run unit tests
cargo check --all-targets
cargo test --lib

# Build a local macOS .app bundle, .dmg installer, and .zip archive into dist/
./scripts/package-macos.sh
```

---

## Architecture

Telluma strictly separates pure domain logic from the GPUI view layer and OS-specific backends:

```text
src/
  main.rs          App entry point, `--mcp` headless dispatch, window & keymap setup
  model/           Pure data types, Markdown parser, settings, sample/guide boards (no GPUI)
  engine/          Pure logic: camera, geometry, Tree-sitter highlight, history/ops,
                   player, editor, presenter, layout, storage (.telluma ZIP),
                   standalone HTML exporter, signed updater (no GPUI, unit-tested)
  theme/           UI tokens and isomorphic Light/Dark canvas templates
  i18n/            Compile-time type-safe English & Chinese localization (no GPUI)
  mcp/             Headless stdio MCP server (9 tools) & client setup helpers
  platform/        Cross-platform abstraction + macOS CoreText/CoreGraphics/AppKit backend
  ui/              GPUI views: canvas, inline editor, order panel, presenter, settings, home
```

All OS-specific code lives under `src/platform/`, keeping the business logic free of `target_os` checks to make future Windows and Linux ports straightforward.

---

## Contributing

Contributions, bug reports, and ideas are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) for development guidelines and architecture conventions.

---

## License

Telluma is licensed under the **GNU General Public License v3.0 or later** (`GPL-3.0-or-later`). See [LICENSE](LICENSE) for the full text.
