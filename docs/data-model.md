# 数据模型与文件格式

所有坐标、尺寸都是**世界坐标**，单位 px（镜头比例为 1 时的屏幕像素）。

## 文档

```rust
struct Document {
    version: u32,              // 文件格式版本，从 1 开始
    template: TemplateId,      // 新建时确定，之后不变。第一版只有 "beige"（米黄）
    nodes: Vec<Node>,
    frees: Vec<FreeElement>,
    edges: Vec<Edge>,
    steps: Vec<Vec<NodeId>>,   // 播放顺序，见下文
    signature: CanvasSignature,// 署名在这张画布上的设置
}
```

ID 用不会重复的整数或 UUID 都行；删除后不复用。

## 节点 `Node`

所有类型共有的字段：

| 字段 | 类型 | 说明 |
|---|---|---|
| `id` | NodeId | |
| `kind` | `Text` / `Sticky` / `Image` / `Code` | |
| `x`, `y` | f32 | 左上角 |
| `w` | f32 | 宽度，用户决定 |
| `min_h` | f32 | 最小高度；实际高度 = max(min_h, 内容高度)。新建的节点为 0 |
| `rotation` | f32 | 角度，默认 0；便签新建时 −2° |
| `style` | StyleSlot | 样式槽位：`Default` 白底 / `Soft` 米色 / `Dark` 深色 / `Accent` 强调 / `Sticky` 便签。代码块固定 `Dark` |
| `breaks` | Vec<usize> | 停顿点，见下文。只有文本卡（有列表时）和代码块用到 |

**高度不存储，每次布局时计算**（内容决定），但布局结果要缓存在内存里，连线、命中测试、吸附都要用它。

各类型自己的字段：

| 类型 | 字段 |
|---|---|
| `Text` | `size`（`S` / `M` / `L`，默认 M）；`tag` 小标签（可空）；`title`（可多行，可空）；`body` 正文（可空，行内标记见下）；`items: Vec<String>` 列表（可空，行内标记同正文）。原型里列表和正文不会同时出现，但数据上允许 |
| `Sticky` | `tag`；`title`（便签的主文字） |
| `Image` | `asset`（文件包里的图片路径）；`crop`（可选，显示区域）；`caption` 标题；`sub` 补充说明 |
| `Code` | `lang`（`python` / `typescript` / `javascript` / `rust` / `shell` / `json`）；`code`（整段文本，按 `\n` 分行）；`title`；`file` 文件名；`line_numbers: bool` |

**正文和列表的行内标记**：只支持两种。`**加粗**`、`` `行内代码` ``。不支持嵌套，不认识的标记原样显示。

**节点名**：播放顺序面板里显示的名字。取 `title` 的第一行（代码块取 `file`，图片取 `caption`），超长截断。不单独存储。

## 停顿点 `breaks`

节点里的「条目」：文本卡是 `items` 的每一项，代码块是 `code` 的每一行。

`breaks` 是一组条目下标，`i` 在里面表示「**第 i 个条目之前要多按一次才出现**」。

- `[]`：一次全部。节点出现时所有条目一起出现。
- `[1, 2, …, n−1]`：逐行。节点出现时带着第 0 条，之后每按一次出一条。
- 包含 `0`：节点出现时一条都不带，先按一次才出第 0 条。
- 其他组合：自定义，比如 `[2]` 表示前两条跟着节点出现，再按一次出剩下的。

**组号**（编辑时左侧显示的 ①②③）：`group(i) = 1 + |{ b ∈ breaks : 0 < b ≤ i }|`。

**这个节点要多按几次**：`presses(node) = breaks.len()`。

**编辑时维护 `breaks`**：
- 在第 i 条后插入一条：所有 `> i` 的停顿点 +1。如果插入前是「逐行」模式（`breaks.len() == 条目数 − 1` 且不含 0），新条目也加一个停顿点（`i+1`），保持逐行。
- 删除第 i 条：去掉等于 i 的，所有 `> i` 的 −1。
- 代码改动后：去掉 `≥ 行数` 的停顿点。
- 退出文字编辑时：删掉空白的列表项，同时修正停顿点。

## 自由元素 `FreeElement`

| 字段 | 说明 |
|---|---|
| `id`, `x`, `y`, `w`, `h` | |
| `kind` | `Label` 纯文字 / `Frame` 分组框 / `Shape` 形状（第一版只有椭圆） |
| `text` | 纯文字的内容；分组框左上角的标题。形状没有 |

自由元素不能连线，不参与播放顺序。**播放时跟随离它最近的节点出现**：按中心点距离找最近的节点（不管它揭示没有），那个节点揭示后它才出现。

## 连线 `Edge`

| 字段 | 说明 |
|---|---|
| `id` | |
| `from`, `to` | NodeId。有方向，箭头画在 `to` 那一端 |
| `label` | 可空 |
| `from_side`, `to_side` | `Auto` / `Top` / `Right` / `Bottom` / `Left`，默认 `Auto` |

- 连线只能连节点，不能连自由元素。
- 同一对节点、同一方向只能有一条。
- 删除节点时，删掉所有和它相连的连线。
- 几何算法见 [play-mode.md](play-mode.md#连线几何)（编辑和播放共用）。

## 播放顺序 `steps`

`steps` 是一个有序列表，每一项是一组节点 ID，同一组的节点在播放时同时出现（按组内顺序依次延迟 140ms 淡入）。

约束：
- **每个节点恰好在一个步骤里。** 新建的节点作为新的一步追加到最后。
- 删除节点后，空的步骤要删掉。
- 自由元素不在 `steps` 里。

`rank(node)` = 节点所在步骤的下标。播放到第 `step` 步时，`rank ≤ step` 的节点都已揭示。

## 署名

**全局设置**（存在 App 的偏好设置里，所有画布共用）：

```rust
struct SignatureSettings {
    items: Vec<SignatureItem>,
    default_position: Corner,   // BottomLeft（默认）/ BottomRight / TopLeft / TopRight
    size: Size3,                // S / M（默认）/ L
}
struct SignatureItem {
    platform: Platform,         // YouTube / X / Bilibili / Douyin / Xiaohongshu / Website / Email / TextOnly / Custom
    custom_icon: Option<Path>,  // platform == Custom 时用户上传的图标
    name: String,               // 频道名或昵称
    handle: String,             // 账号，可空
    enabled: bool,
}
```

**单画布设置**（存在文档里）：

```rust
struct CanvasSignature {
    visible: bool,              // 默认 true
    position: Option<Corner>,   // None = 用全局默认位置
}
```

## 文件格式

一个画布是一个**标准 ZIP 单文件容器**，扩展名 `.telluma`（在 macOS 和 Windows 上均表现为单个文件，可直接双击打开、系统面板读写、网盘与聊天软件传输，改后缀为 `.zip` 即可检视与恢复）：

```text
我的画布.telluma（标准 ZIP 文件）
  manifest.json           文件包元数据（format_version / board_version / app_version）
  document.json           Document 序列化结果（serde_json，带 version）
  assets/<sha256>.<ext>   导入的图片，以内容哈希命名去重（内部路径统一使用 /）
  thumbnail.png           缩略图，欢迎窗口「最近打开」用；保存时生成，约 480×300
```

- `manifest.json` 记录顶层文件包格式版本（`format_version`，从 `1` 开始）、内部画板文档版本（`board_version`）和创建它的 Telluma 版本号（`app_version`），便于后续做容器级兼容与迁移；缺省 `manifest.json` 的旧版 `.telluma` 文件默认按 `format_version = 1` 兼容读取。
- 图片本身已压缩，在 ZIP 内采用 `Stored` 无损直存（零重复压缩开销）；保存时先写临时文件再原子替换，防止中途崩溃写坏原文件。
- 图片导入时**复制**进 `.telluma` 文件内，原图移动、删除都不影响画布。
- 读旧版本文件时按 `format_version` / `version` 迁移。不认识的字段**直接忽略**，重新保存时不会写回（第一版简化处理，不做未知字段保留）。
- 读到比当前 App 更新的 `format_version` 或 `version` 时**不打开**，提示「这个画布是用更新版本的 Telluma 创建的，请升级后再打开」，避免旧版本保存时丢掉新字段。
- 自动保存、新建未命名画布的规则见 [app-shell.md](app-shell.md)。
