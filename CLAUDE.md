# Telluma

在无限画布上播放的演示应用（macOS 桌面），用 Rust + gpui 实现。

## 设计源

- 原型：Telluma Design 画布 https://claude.ai/artifact/7T5Dp3M5Ri68UEfjcqmL1y，画板 `Main.dc.html`「播放模式」。
- 规格：[docs/design-spec.md](docs/design-spec.md)，包括设计 token、内容、几何算法、状态机和验收标准。**以这份规格为实现依据。**
- 原型的 `.dc.html` 只能在画布环境中运行，只用来提取规格，不要逐行翻译。
- 原型改动后的同步流程：读取画布最新版 → 和上次的快照对比 → 先更新规格 → 再改代码。

## 技术栈

- gpui 和 gpui_platform 都锁定在 zed 的同一个 commit（见 `Cargo.toml` 的 `rev`）。升级时两个一起改，并单独提交。
- gpui 几乎没有文档。写代码前，先查锁定版本的源码和示例：`~/.cargo/git/checkouts/zed-*/<rev 前缀>/crates/gpui/`（其中 `examples/` 最有用），不要凭记忆假设 API。

## 模块分工（目标结构）

```
src/
  main.rs      启动、打开窗口
  theme.rs     设计 token：颜色、字号、圆角、动效时长和缓动
  content.rs   节点、连线、播放顺序（数据，可替换）
  player.rs    播放状态机（step / overview / peek / all / fullscreen）
  camera.rs    镜头计算、插值、缓动、贝塞尔曲线和连线几何
  view/        gpui 视图：画布、节点卡片、连线、播放条、署名
```

- `player.rs` 和 `camera.rs` 是纯逻辑，**不依赖 gpui**，必须有单元测试。
- 颜色、尺寸、时长不要在视图代码里写死，一律从 `theme.rs` 取。
- gpui 不能对整棵元素树做缩放。节点的位置、尺寸、字号、圆角、内边距都要按镜头比例 `s` 自己换算。

## 命令

```bash
cargo check
cargo test
cargo run
```

## 约定

- 代码注释和面向用户的文字使用中文，标识符使用英文。
- 每完成一个可运行的阶段就运行应用，截图和原型对比。
