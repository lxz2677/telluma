# Telluma

macOS 上的无限画布工具：把要点摆在画布上、用箭头连起来，录视频时按键逐个揭示，镜头飞到当前要点。有编辑和播放两种模式。用 Rust + gpui 实现。

## 设计源

- **规格**：[docs/](docs/README.md)，从 [docs/README.md](docs/README.md) 开始读。**以这组文档为实现依据**，文档和原型不一致时以文档为准。
- **进度与决策沉淀**：[docs/PROGRESS.md](docs/PROGRESS.md) 记录已完成阶段、相对初版规格拍板的交互调整与后续计划，新开对话先读它再继续。
- **发版与回滚 SOP**：[docs/releasing.md](docs/releasing.md) 记录桌面端发版红线、标准步骤、双仓库架构与紧急回滚方法，执行发版前必须先读。
- **原型**：Telluma 设计画布 https://claude.ai/artifact/7T5Dp3M5Ri68UEfjcqmL1y，本地副本在 [prototype/](prototype/)。主画板是「编辑 + 播放」（`prototype/edit-and-play.dc.html`）。
- 原型的 `.dc.html` 只能在设计画布里运行，只用来对照效果和细节，**不要逐行翻译**。
- 原型改动后的同步流程：读取画布最新版 → 和 `prototype/` 里的副本对比 → 先更新 `docs/` → 再改代码。

## 技术栈

- gpui 和 gpui_platform 都锁定在 zed 的同一个 commit（见 `Cargo.toml` 的 `rev`）。升级时两个一起改，并单独提交。
- gpui 几乎没有文档。写代码前，先查锁定版本的源码和示例：`~/.cargo/git/checkouts/zed-*/<rev 前缀>/crates/gpui/`（其中 `examples/` 最有用），不要凭记忆假设 API。
- gpui 没有提供的原生桌面能力（系统强调色、16:9 窗口尺寸、隐身提词窗、鼠标隐藏）通过 `src/platform/` 抽象，macOS 专属实现集中放在 `src/platform/mac/{renderer,shell}.rs`（通用计算与 Logo 配方在 `src/platform/{common,icon}.rs`）。播放时隐藏标题栏直接用 gpui 的 `Window::set_native_titlebar_visibility`。

## 模块分工（目标结构）

详细说明见 [docs/macos-and-gpui.md](docs/macos-and-gpui.md#建议的模块)。

```
src/
  main.rs        启动、菜单栏、窗口
  theme/         ui.rs 界面 token · template.rs 模板与动效参数
  doc/           model.rs 数据 · ops.rs 修改操作 · history.rs 撤销 · file.rs 文件包
  geometry.rs    连线几何、命中测试、吸附
  camera.rs      镜头计算、插值、缓动
  player.rs      播放状态机
  editor.rs      编辑状态
  highlight.rs   代码高亮
  platform/      mod.rs · common.rs · icon.rs · mac/{renderer,shell}.rs
  view/          gpui 视图
```

- `doc/`、`geometry.rs`、`camera.rs`、`player.rs`、`editor.rs`、`highlight.rs` 是纯逻辑，**不依赖 gpui**，必须有单元测试。
- 颜色、尺寸、时长不要在视图代码里写死：界面的从 `theme/ui.rs` 取，画布内容的从当前模板取。**界面和模板是两层，不要混用**（见 [docs/ui-and-templates.md](docs/ui-and-templates.md)）。
- 界面强调色从系统读取，不要写死蓝色。
- gpui 不能对整棵元素树做缩放。节点的位置、尺寸、字号、圆角、内边距都要按镜头比例 `s` 自己换算。
- 所有修改文档的操作都经过 `doc/ops.rs`，由它负责记录撤销。
- 只用系统字体（SF Pro / 苹方 / SF Mono），不打包字体文件。

## 建议的开发顺序

1. `doc/model.rs` + 内置的示例画布（数据见 [docs/sample-canvas.md](docs/sample-canvas.md)）
2. `geometry.rs`、`camera.rs`、`player.rs` 和测试
3. 画布渲染 + 播放模式（先用示例画布，可以直接跑起来看效果）
4. 编辑模式：选择、移动、吸附、连线、新建、删除、撤销
5. 文字编辑、代码高亮、揭示设置、播放顺序面板
6. 文件包读写、自动保存、欢迎窗口、设置窗口、菜单栏
7. macOS 原生：强调色、播放时隐藏标题栏、最大 16:9、鼠标隐藏

## 命令

```bash
cargo check
cargo test
cargo run
```

## 工程与交互原则（大道至简）

- **拒绝打补丁**：遇到 bug 或交互别扭时，先回到用户真正的目标，优先寻找最简单、直接、稳定的解法，**不要层层叠加 hack / 补丁**。如果发现已经在给上一层补丁打补丁，立刻停下来，从交互或架构本身寻找更干净的替代方案并与用户对齐。
- **零过度设计**：功能围绕核心体验保持克制，砍掉多余的交互层级与视觉噪音，让每一步操作直观、一眼可懂。
- **简单 ≠ 重复造轮子**：成熟稳定的第三方库与系统原生能力该用就用；这里的「简单」指的是方案本身干净直接、维护成本低、不与底层框架硬碰硬。

## 约定

- 代码注释和面向用户的文字使用中文，标识符使用英文。
- 每完成一个可运行的阶段就运行应用，截图和原型对比。
- 对照各文档末尾的「验收」清单检查。
