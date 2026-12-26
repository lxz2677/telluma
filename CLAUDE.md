# Telluma

macOS 上的无限画布演示与叙事工具：把要点摆在画布上、用箭头连起来，录屏或演讲时按键逐个揭示，镜头平滑飞到当前要点。基于 Rust + GPUI 实现，基于 GPL-3.0-or-later 开源。

## 关键参考

- **用户说明**：[README.md](README.md)（英文）/ [README_ZH.md](README_ZH.md)（中文）
- **发版与回滚 SOP**：[docs/releasing.md](docs/releasing.md)（执行发版前必须先读；所有安装包与签名更新包均直接通过 GitHub Releases 分发）
- **变更记录**：[CHANGELOG.md](CHANGELOG.md)（同时内嵌为应用内「更新日志」与发版 Release Notes 单一真源）

## 技术栈与实现约定

- `gpui` 和 `gpui_platform` 都精确锁定在 crates.io 的同一个版本（见 `Cargo.toml`，源自独立仓库 `zed-industries/gpui`）。升级时两个一起改，并单独提交。
- 涉及 GPUI API 时，优先查阅官方文档（`https://gpui.rs/`）以及当前锁定版本的源码与示例：`~/.cargo/registry/src/index.crates.io-*/gpui-<版本>/`（其中 `examples/` 最有用），不要凭记忆假设 API。
- 所有系统原生能力（CoreText/CoreGraphics 离屏光栅化与测高、系统强调色监听、最大 16:9 窗口尺寸、录屏隐身提词窗、鼠标隐藏等）全部收口在 `src/platform/` 下，业务层保持零 `target_os` 条件编译。
- 界面 token 与画布模板严格解耦：应用界面从 `src/theme/ui.rs` 取值，画布内容从当前模板（`src/theme/template.rs`、`src/theme/presets.rs`）取值，所有模板数据结构完全同构。
- 卡片与标签通过离屏 Retina 光栅化烘焙为纹理并在 GPU 上平滑缩放；所有修改文档的操作统一经由 `src/engine/ops.rs`（`BoardStore`）记录撤销。
- 只用系统字体（SF Pro / 苹方 / SF Mono），不打包字体文件。

## 模块结构

```text
src/
  main.rs          应用入口、`--mcp` 无头分流、窗口与快捷键注册
  lib.rs           Crate 根导出
  model/           纯数据结构、Markdown 解析、全局设置、内置示例与双语指南（零 GPUI 依赖）
  engine/          纯逻辑引擎（零 GPUI 依赖，全部配单元测试）：
                   camera / geometry / highlight / history / ops / player /
                   presenter / layout / editor/ / export_html/ / storage / updater
  theme/           应用界面 token（ui.rs）与多套浅/深同构模板（template.rs / presets.rs）
  i18n/            编译期类型安全中英双语模块（零 GPUI 依赖）
  mcp/             内置 stdio JSON-RPC 2.0 MCP 服务端（9 个工具）与多客户端配置辅助
  platform/        跨平台门面（mod.rs / common.rs / icon.rs）与 macOS 后端（mac/{renderer,shell}.rs）
  ui/              GPUI 视图层（canvas/、presenter、order_panel、settings_window/、welcome、changelog_window 等）
```

## 常用命令

```bash
cargo check --all-targets
cargo test --lib
cargo run
./scripts/package-macos.sh
```

## 工程与交互原则（大道至简）

- **拒绝打补丁**：遇到 bug 或交互别扭时，先回到用户真正的目标，优先寻找最简单、直接、稳定的解法，不要层层叠加 hack / 补丁。
- **零过度设计**：功能围绕核心体验保持克制，砍掉多余的交互层级与视觉噪音，让每一步操作直观、一眼可懂。
- **简单 ≠ 重复造轮子**：成熟稳定的第三方库与系统原生能力该用就用，维护成本低、不与底层框架硬碰硬。
- **质量门禁**：保持 `cargo check --all-targets` 0 警告、`cargo test --lib` 全绿；涉及未提交的远端操作（`git push` / 推送 tag）必须先获得用户明确确认。
