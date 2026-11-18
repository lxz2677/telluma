# 原型副本

从 Telluma 设计画布（https://claude.ai/artifact/7T5Dp3M5Ri68UEfjcqmL1y）导出的画板源码，2026-11-18 的版本。

| 文件 | 画布里的画板 |
|---|---|
| `edit-and-play.dc.html` | 编辑 + 播放（画布里叫 `Edit.dc.html`） |
| `welcome.dc.html` | 欢迎窗口 |
| `settings.dc.html` | 设置窗口 |
| `empty.dc.html` | 空画布（嵌入了 `Edit.dc.html`，所以本地单独打开不能运行） |

这些文件只能在设计画布里运行，用来对照效果和细节，**不要逐行翻译成 Rust**。规格以 `docs/` 为准。

原型里有几处是演示用的，第一版不实现：「循环」组合卡、「手脚」卡里的 2×2 工具标签格子。图片节点是占位图。
