# Telluma 第一版 · 设计文档

Telluma 是一个 macOS 上的无限画布工具，给做科技、AI 类视频的创作者用：先把要点（文字卡片、图片、代码）摆在画布上，用箭头连起来；录视频时按键盘一个个揭示，镜头平滑飞到当前要点。核心理念是「把一件事讲清楚」。

**这组文档是实现第一版的唯一依据。** 原型只用来看效果和对照细节，两者不一致时以文档为准；文档没写清楚的地方，再去看原型。

## 文档目录

| 文档 | 内容 |
|---|---|
| [overview.md](overview.md) | 产品定位、第一版范围、明确不做的东西 |
| [data-model.md](data-model.md) | 节点、连线、播放步骤、停顿点、自由元素、署名；文件格式 |
| [play-mode.md](play-mode.md) | 播放：状态、按键、揭示规则、镜头、动画时长、界面显隐 |
| [edit-mode.md](edit-mode.md) | 编辑：新建、选择、移动吸附、连线、文字编辑、播放顺序面板、撤销 |
| [ui-and-templates.md](ui-and-templates.md) | 界面层和模板层的分工；界面配色；米黄模板的样式槽位；字体 |
| [app-shell.md](app-shell.md) | 启动、欢迎窗口、新建、空画布、保存、设置窗口、菜单栏 |
| [macos-and-gpui.md](macos-and-gpui.md) | 窗口行为、系统强调色、全屏、录制尺寸，以及 GPUI 实现要点 |
| [sample-canvas.md](sample-canvas.md) | 内置示例画布「AI Agent 是怎么工作的」的完整数据 |
| [releasing.md](releasing.md) | 桌面端发版 SOP（Agent / 人工）、自动更新架构、回滚与运维手册 |

## 原型

在线原型（可交互）：Telluma 设计画布 https://claude.ai/artifact/7T5Dp3M5Ri68UEfjcqmL1y

| 画板 | 本地副本 | 看什么 |
|---|---|---|
| 编辑 + 播放 | [prototype/edit-and-play.dc.html](../prototype/edit-and-play.dc.html) | 编辑模式全部交互；⌘⏎ 进入播放，Esc 回到编辑 |
| 欢迎窗口 | [prototype/welcome.dc.html](../prototype/welcome.dc.html) | 启动时没有打开的画布时显示 |
| 设置窗口 | [prototype/settings.dc.html](../prototype/settings.dc.html) | 署名 / 播放 / 通用三页 |
| 空画布 | [prototype/empty.dc.html](../prototype/empty.dc.html) | 新建画布后的样子（嵌入了编辑画板） |

原型是网页技术写的 `.dc.html`，只能在设计画布里运行。**不要逐行翻译成 Rust**：它的动画靠 CSS 过渡、缩放靠 CSS transform，这些在 GPUI 里都要换成自己的实现方式（见 [macos-and-gpui.md](macos-and-gpui.md)）。原型里的数值（颜色、时长、尺寸、阈值）都已经抄进文档，以文档为准。

## 名词

| 名词 | 意思 |
|---|---|
| 画布 | 一个文件，就是一期视频的全部内容 |
| 节点 | 画布上能连线、参与播放顺序的卡片：文本卡、便签、图片、代码 |
| 自由元素 | 不能连线、不参与播放顺序的装饰：纯文字、分组框、形状 |
| 步骤 | 播放顺序里的一项，包含一个或多个节点；同一步的节点同时出现 |
| 条目 | 节点内部可以逐条揭示的单位：文本卡的列表项、代码块的行 |
| 停顿点 | 条目之间「要多按一次才继续」的位置 |
| 回看 | 播放时点击已揭示的节点临时查看，不改变播放进度 |
| 全景 | 镜头拉远，框住所有已揭示的内容 |
| 预览全部 | 按住 F，连还没揭示的节点也以虚影显示 |
| 模板 | 画布内容的外观：底色、卡片样式、箭头颜色、字体 |
| 界面 | App 自己的工具条、面板、菜单、播放条，不随模板变化 |
| 署名 | 播放时固定在画面角落的频道名、账号 |
