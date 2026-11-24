//! Built-in sample board ("AI Agent 是怎么工作的") for development and tests only.
//!
//! Gated behind `#[cfg(any(test, debug_assertions))]` so it is never compiled into release builds.
//! Content matches `docs/sample-canvas.md`.

use crate::i18n::Lang;

use super::{
    BOARD_VERSION, Board, CanvasSignature, CardSurface, Chapter, ChapterId, CodeLang, Edge, EdgeId,
    FreeContent, FreeElement, FreeId, ImageFrame, Node, NodeContent, NodeId, ShapeKind, Side,
    StyleId, TemplateId, TextAlign, TextSize,
};

/// Build a deterministic node ID from the spec index (`0..=10`).
pub const fn sample_node_id(index: u128) -> NodeId {
    NodeId::from_u128(0x0001_0000 + index)
}

/// Build a deterministic free-element ID from the spec index (`100..=102`).
pub const fn sample_free_id(index: u128) -> FreeId {
    FreeId::from_u128(0x0002_0000 + index)
}

/// Build a deterministic edge ID from the edge index.
pub const fn sample_edge_id(index: u128) -> EdgeId {
    EdgeId::from_u128(0x0003_0000 + index)
}

/// Build a deterministic chapter ID from the chapter index.
pub const fn sample_chapter_id(index: u128) -> ChapterId {
    ChapterId::from_u128(0x0004_0000 + index)
}

const AGENT_PY: &str = "\
def run_agent(goal):
    memory = []
    while True:
        step = model.think(goal, memory)  # 思考
        if step.finished:
            return step.answer
        result = tools.run(step.action)   # 行动
        memory.append(result)             # 观察";

const ZSH_LOG: &str = "\
$ agent run \"修复登录页的报错\"
● 读取 src/login.ts
● 修改第 42 行：补上空值判断
✓ 运行测试\u{3000}12 passed";

const TOOLS_TS: &str = "\
const tools = [
  {
    name: \"search_web\",
    description: \"搜索网页\",
    input: { query: \"string\" },
  },
];";

const GUIDE_SHORTCUTS_SH_ZH: &str = "\
$ ⌘⏎        # 从第一步开始播放
$ ⌥⌘R       # 窗口调为最大 16:9（录屏推荐）
$ ⇧⌘E       # 导出为离线 HTML（浏览器讲课）
$ ⌘\\        # 展开 / 收起左侧播放顺序面板
$ ⌘,        # 打开设置（配置频道署名与播放偏好）
✓ ⌘/        # 随时呼出完整快捷键一览";

const GUIDE_SHORTCUTS_SH_EN: &str = "\
$ ⌘⏎        # Play from the first step
$ ⌥⌘R       # Fit window to max 16:9 (recording)
$ ⇧⌘E       # Export standalone offline HTML
$ ⌘\\        # Toggle the Play Order panel
$ ⌘,        # Open Settings (signature & playback)
✓ ⌘/        # View all keyboard shortcuts anytime";

/// Construct the user-facing interactive onboarding guide board in Simplified Chinese.
pub fn guide_board() -> Board {
    guide_board_for(Lang::Zh)
}

/// Construct the localized interactive onboarding guide board (`Telluma 使用指南` / `Telluma User Guide`).
///
/// Designed to be both readable at a glance in edit mode and playable step-by-step (`⌘⏎`) so
/// first-time users learn Telluma's workflow by experiencing it directly.
pub fn guide_board_for(lang: Lang) -> Board {
    let n = sample_node_id;

    let (
        md_welcome,
        md_sticky,
        md_step1,
        md_step2,
        md_step3,
        md_play,
        code_title,
        code_file,
        code_body,
        md_creator,
        md_cta,
        frame_title,
        label_text,
        label_w,
        e0,
        e5,
        e7,
        e8,
    ) = match lang {
        Lang::Zh => (
            "\
> 欢迎使用 Telluma
# 用一张无限画布
# 把一件事讲清楚
先搭好结构，再按 `⌘⏎` 丝滑讲给观众看。",
            "\
> 试试按 ⌘⏎
# 这张画布本身就是一份可播放的说明书
按 `→` 或 `空格` 跟着镜头一步步看完；随时按 `Esc` 回到编辑模式。",
            "\
> 第一步 · 建卡片
# 双击空白或按快捷键
1. 左侧工具条或按 `T / I / C / S` 建卡
2. 按 `⌘V` 智能粘贴图片、代码或文本
3. 拖入本地图片直接生成图片卡",
            "\
> 第二步 · 理结构
# 拖拉连线与多卡分组
1. 选中卡片后从**四周蓝点**拖出箭头
2. 多选卡片按 `L` 一键按顺序连线
3. 按 `G` 把多张卡片合为**同一步**揭示",
            "\
> 第三步 · 排节奏
# 播放顺序与章节进度
1. 按 `⌘\\` 展开左侧**播放顺序面板**
2. 拖拽重排或合步，双击可**自定义步骤名**
3. 点 **+ 章节** 分段，一键开启顶部**章节进度条**",
            "\
> 播放与录屏核心技巧
# 丝滑飞镜 · 随心掌控
1. 按 `→` / `空格` 下一步，`←` 回退一步
2. 短按 `F` 看已讲全景，长按 `F` 锁存全图直达
3. 按 `⌥⌘R` 一键调成最大 **16:9** 录屏窗口",
            "高频快捷键",
            "按 ⌘/ 查看全部",
            GUIDE_SHORTCUTS_SH_ZH,
            "\
> 创作者与分享细节
# 署名、自动保存与 HTML 导出
1. 按 `⌘,` 配置 **YouTube / 𝕏 / 自定义 Logo** 署名
2. 点击顶部标题原地重命名，修改**自动保存**
3. 按 `⇧⌘E` 或 **文件 › 导出为 › HTML…** 生成单文件离线讲义（支持翻页笔与触屏）",
            "\
> 现在就开始
# 按 ⌘N 新建
# 你的第一张画布
随时按 `⌘/` 打开快捷键面板。",
            "三步上手",
            "讲解与录屏",
            140.0,
            "先体验播放",
            "开始讲",
            "快捷键",
            "创作与导出",
        ),
        Lang::En => (
            "\
> Welcome to Telluma
# One infinite canvas
# to make ideas click
Structure your story, then press `⌘⏎` to present it smoothly.",
            "\
> Try pressing ⌘⏎
# This board is a playable guide
Use `→` or `Space` to step through; press `Esc` anytime to edit.",
            "\
> Step 1 · Create
# Add cards in seconds
1. Use the toolbar or press `T / I / C / S`
2. Press `⌘V` to paste images, code, or text
3. Drop local images right onto the canvas",
            "\
> Step 2 · Structure
# Connect & group cards
1. Drag arrows from a card's **blue ports**
2. Shift-select cards and press `L` to link
3. Press `G` to reveal cards in **one step**",
            "\
> Step 3 · Pace
# Play Order & Chapters
1. Press `⌘\\` to open **Play Order**
2. Drag to reorder or double-click to **rename**
3. Add **+ Chapter** for the **top progress bar**",
            "\
> Presenting & Recording
# Smooth camera, total control
1. `→` / `Space` for next step, `←` to go back
2. Tap `F` for overview; hold `F` to jump anywhere
3. Press `⌥⌘R` to fit your window to exact **16:9**",
            "Key Shortcuts",
            "Press ⌘/ for all",
            GUIDE_SHORTCUTS_SH_EN,
            "\
> Built for Creators
# Signature, Autosave & HTML
1. Press `⌘,` for **YouTube / 𝕏 / logo** watermark
2. Click the title bar to rename — **autosaves**
3. Press `⇧⌘E` (**File › Export As › HTML…**) for an offline file with clicker & touch support",
            "\
> Ready to Start
# Press ⌘N to create
# your first board
Hit `⌘/` anytime for the full shortcut cheat sheet.",
            "Quick Start",
            "Present & Record",
            170.0,
            "Try Play Mode",
            "Present",
            "Shortcuts",
            "Share & Export",
        ),
    };

    let (step_card_w, step_y1, step_y2, step_y3, frame_y, frame_w, frame_h) = match lang {
        Lang::Zh => (420.0, -110.0, 180.0, 470.0, -165.0, 480.0, 910.0),
        Lang::En => (440.0, -140.0, 165.0, 470.0, -195.0, 500.0, 950.0),
    };
    let right_dx = if lang == Lang::En { 20.0 } else { 0.0 };

    let nodes = vec![
        // 0: Welcome title card
        Node {
            id: n(0),
            x: -220.0,
            y: -120.0,
            w: 540.0,
            min_h: 240.0,
            rotation: 0.0,
            style: StyleId::soft(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::L,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: md_welcome.into(),
            },
        },
        // 1: Play-me-first sticky note
        Node {
            id: n(1),
            x: -150.0,
            y: 280.0,
            w: 380.0,
            min_h: 195.0,
            rotation: -2.0,
            style: StyleId::sticky(),
            group_id: None,
            content: NodeContent::Sticky {
                markdown: md_sticky.into(),
            },
        },
        // 2: Step 1 — Create cards
        Node {
            id: n(2),
            x: 500.0,
            y: step_y1,
            w: step_card_w,
            min_h: 230.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: md_step1.into(),
            },
        },
        // 3: Step 2 — Connect & group
        Node {
            id: n(3),
            x: 500.0,
            y: step_y2,
            w: step_card_w,
            min_h: 230.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: md_step2.into(),
            },
        },
        // 4: Step 3 — Order & Markdown edit
        Node {
            id: n(4),
            x: 500.0,
            y: step_y3,
            w: step_card_w,
            min_h: 230.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: md_step3.into(),
            },
        },
        // 5: Dark core card — Playback & recording tips
        Node {
            id: n(5),
            x: 1140.0 + right_dx,
            y: 145.0,
            w: 460.0,
            min_h: 260.0,
            rotation: 0.0,
            style: StyleId::dark(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: md_play.into(),
            },
        },
        // 6: Code card — Quick shortcut cheatsheet
        Node {
            id: n(6),
            x: 1780.0 + right_dx,
            y: -80.0,
            w: 480.0,
            min_h: 230.0,
            rotation: 0.0,
            style: StyleId::dark(),
            group_id: None,
            content: NodeContent::Code {
                title: code_title.into(),
                file: code_file.into(),
                lang: CodeLang::Shell,
                code: code_body.into(),
                line_numbers: false,
            },
        },
        // 7: Creator details — Signature, autosave & HTML export
        Node {
            id: n(7),
            x: 1780.0 + right_dx,
            y: 345.0,
            w: 480.0,
            min_h: 245.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: md_creator.into(),
            },
        },
        // 8: Accent closing CTA card
        Node {
            id: n(8),
            x: 2450.0 + right_dx,
            y: 135.0,
            w: 480.0,
            min_h: 230.0,
            rotation: 0.0,
            style: StyleId::accent(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::L,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: md_cta.into(),
            },
        },
    ];

    let frees = vec![
        // Grouping frame wrapping the 3 workflow cards
        FreeElement {
            id: sample_free_id(100),
            x: 470.0,
            y: frame_y,
            w: frame_w,
            h: frame_h,
            group_id: None,
            content: FreeContent::Frame {
                title: frame_title.into(),
                style: StyleId::default_slot(),
            },
        },
        // Subtle floating label above the dark playback card
        FreeElement {
            id: sample_free_id(101),
            x: 1140.0 + right_dx,
            y: 96.0,
            w: label_w,
            h: 24.0,
            group_id: None,
            content: FreeContent::Label {
                text: label_text.into(),
            },
        },
    ];

    let edge = |idx: u128, from: u128, to: u128, label: &str, from_side: Side, to_side: Side| Edge {
        id: sample_edge_id(idx),
        from: n(from),
        to: n(to),
        label: label.into(),
        from_side,
        to_side,
    };

    let edges = vec![
        edge(0, 0, 1, e0, Side::Bottom, Side::Top),
        edge(1, 1, 2, "", Side::Right, Side::Left),
        edge(2, 1, 3, "", Side::Right, Side::Left),
        edge(3, 1, 4, "", Side::Right, Side::Left),
        edge(4, 2, 5, "", Side::Right, Side::Left),
        edge(5, 3, 5, e5, Side::Right, Side::Left),
        edge(6, 4, 5, "", Side::Right, Side::Left),
        edge(7, 5, 6, e7, Side::Right, Side::Left),
        edge(8, 5, 7, e8, Side::Right, Side::Left),
        edge(9, 6, 8, "", Side::Right, Side::Left),
        edge(10, 7, 8, "", Side::Right, Side::Left),
    ];

    let steps = vec![
        vec![n(0)],
        vec![n(1)],
        vec![n(2), n(3), n(4)],
        vec![n(5)],
        vec![n(6), n(7)],
        vec![n(8)],
    ];

    let (step_names, chapters) = match lang {
        Lang::Zh => (
            vec![
                "欢迎开场".into(),
                "体验播放".into(),
                "建卡 · 连线 · 排节奏".into(),
                "播放与录屏".into(),
                "快捷键与导出".into(),
                "开始创作".into(),
            ],
            vec![
                Chapter {
                    id: sample_chapter_id(0),
                    title: "快速认识".into(),
                    start_step: 0,
                },
                Chapter {
                    id: sample_chapter_id(1),
                    title: "三步上手".into(),
                    start_step: 2,
                },
                Chapter {
                    id: sample_chapter_id(2),
                    title: "播放与导出".into(),
                    start_step: 3,
                },
                Chapter {
                    id: sample_chapter_id(3),
                    title: "开始创作".into(),
                    start_step: 5,
                },
            ],
        ),
        Lang::En => (
            vec![
                "Welcome".into(),
                "Playable Guide".into(),
                "Create, Link & Pace".into(),
                "Present & Record".into(),
                "Shortcuts & Export".into(),
                "Get Started".into(),
            ],
            vec![
                Chapter {
                    id: sample_chapter_id(0),
                    title: "Overview".into(),
                    start_step: 0,
                },
                Chapter {
                    id: sample_chapter_id(1),
                    title: "Quick Start".into(),
                    start_step: 2,
                },
                Chapter {
                    id: sample_chapter_id(2),
                    title: "Present & Export".into(),
                    start_step: 3,
                },
                Chapter {
                    id: sample_chapter_id(3),
                    title: "Get Started".into(),
                    start_step: 5,
                },
            ],
        ),
    };

    Board {
        version: BOARD_VERSION,
        template: TemplateId::Beige,
        nodes,
        frees,
        edges,
        steps,
        step_names,
        step_notes: Vec::new(),
        chapters,
        show_progress: true,
        signature: CanvasSignature::default(),
    }
}

/// Construct the built-in sample board.
pub fn sample_board() -> Board {
    let n = sample_node_id;

    let nodes = vec![
        // 0: Title card
        Node {
            id: n(0),
            x: -200.0,
            y: -120.0,
            w: 560.0,
            min_h: 260.0,
            rotation: 0.0,
            style: StyleId::soft(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::L,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: "\
# AI Agent
# 是怎么工作的？
从一个问题开始，拆成三块，再拼回去。"
                    .into(),
            },
        },
        // 1: Opening question sticky note
        Node {
            id: n(1),
            x: -140.0,
            y: 400.0,
            w: 340.0,
            min_h: 210.0,
            rotation: -2.5,
            style: StyleId::sticky(),
            group_id: None,
            content: NodeContent::Sticky {
                markdown: "\
> 先问一个问题
# 聊天机器人只会回答，Agent 为什么能把事做完？"
                    .into(),
            },
        },
        // 2: Brain card
        Node {
            id: n(2),
            x: 530.0,
            y: 390.0,
            w: 400.0,
            min_h: 250.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: "\
> 大脑
# 大模型负责「想」
1. **理解**你的目标
2. 把大任务拆成小步骤
3. 决定下一步用哪个工具"
                    .into(),
            },
        },
        // 3: Tools card (body + list items)
        Node {
            id: n(3),
            x: 520.0,
            y: 60.0,
            w: 420.0,
            min_h: 290.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: "\
> 手脚
# 工具负责「做」
模型通过 `tool_use` 调用外部能力：
1. 搜索网页
2. 读写文件
3. 运行代码
4. 调用 API"
                    .into(),
            },
        },
        // 4: Memory card
        Node {
            id: n(4),
            x: 540.0,
            y: 680.0,
            w: 380.0,
            min_h: 210.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::S,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: "\
> 记忆
# 上下文负责「记」
把每一步的**结果**记下来，下一轮还能接着用。"
                    .into(),
            },
        },
        // 5: Core loop card (dark text card with body + list)
        Node {
            id: n(5),
            x: 1560.0,
            y: 440.0,
            w: 600.0,
            min_h: 300.0,
            rotation: 0.0,
            style: StyleId::dark(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: "\
> 核心 · 循环
# 思考 → 行动 → 观察
一直转，直到目标完成。
1. **思考**：下一步做什么
2. **行动**：调用一个工具
3. **观察**：看结果对不对"
                    .into(),
            },
        },
        // 6: Example image card (placeholder)
        Node {
            id: n(6),
            x: 1720.0,
            y: -330.0,
            w: 460.0,
            min_h: 340.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Image {
                asset: None,
                crop: None,
                frame: ImageFrame::None,
                markdown: "\
# 举个例子：让它修一个 bug
读报错 → 改代码 → 跑测试 → 再看结果"
                    .into(),
            },
        },
        // 7: Python code block
        Node {
            id: n(7),
            x: 2400.0,
            y: 20.0,
            w: 560.0,
            min_h: 340.0,
            rotation: 0.0,
            style: StyleId::dark(),
            group_id: None,
            content: NodeContent::Code {
                lang: CodeLang::Python,
                code: AGENT_PY.into(),
                title: "写成代码，就这么几行".into(),
                file: "agent.py".into(),
                line_numbers: true,
            },
        },
        // 8: Shell output code block
        Node {
            id: n(8),
            x: 2400.0,
            y: 540.0,
            w: 520.0,
            min_h: 230.0,
            rotation: 0.0,
            style: StyleId::dark(),
            group_id: None,
            content: NodeContent::Code {
                lang: CodeLang::Shell,
                code: ZSH_LOG.into(),
                title: "终端".into(),
                file: "zsh".into(),
                line_numbers: false,
            },
        },
        // 9: TypeScript tool definition code block
        Node {
            id: n(9),
            x: 1080.0,
            y: -380.0,
            w: 440.0,
            min_h: 290.0,
            rotation: 0.0,
            style: StyleId::dark(),
            group_id: None,
            content: NodeContent::Code {
                lang: CodeLang::TypeScript,
                code: TOOLS_TS.into(),
                title: "一个工具长这样".into(),
                file: "tools.ts".into(),
                line_numbers: false,
            },
        },
        // 10: One-line summary card
        Node {
            id: n(10),
            x: 3080.0,
            y: 270.0,
            w: 460.0,
            min_h: 230.0,
            rotation: 1.5,
            style: StyleId::accent(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: "\
> 一句话总结
# Agent =
# 模型 + 工具 + 循环"
                    .into(),
            },
        },
    ];

    let frees = vec![
        FreeElement {
            id: sample_free_id(100),
            x: 480.0,
            y: 20.0,
            w: 500.0,
            h: 910.0,
            group_id: None,
            content: FreeContent::Frame {
                title: "Agent 的三块拼图".into(),
                style: StyleId::default_slot(),
            },
        },
        FreeElement {
            id: sample_free_id(101),
            x: 1562.0,
            y: 368.0,
            w: 110.0,
            h: 44.0,
            group_id: None,
            content: FreeContent::Label {
                text: "拼回去".into(),
            },
        },
        FreeElement {
            id: sample_free_id(102),
            x: 1866.0,
            y: -268.0,
            w: 210.0,
            h: 120.0,
            group_id: None,
            content: FreeContent::Shape {
                shape: ShapeKind::Ellipse,
            },
        },
    ];

    let edge = |idx: u128, from: u128, to: u128, label: &str, from_side: Side, to_side: Side| {
        Edge {
            id: sample_edge_id(idx),
            from: n(from),
            to: n(to),
            label: label.into(),
            from_side,
            to_side,
        }
    };

    let edges = vec![
        edge(0, 0, 1, "", Side::Auto, Side::Auto),
        edge(1, 1, 3, "", Side::Auto, Side::Auto),
        edge(2, 1, 2, "", Side::Auto, Side::Auto),
        edge(3, 1, 4, "", Side::Auto, Side::Auto),
        edge(4, 3, 9, "长这样", Side::Auto, Side::Auto),
        edge(5, 3, 5, "", Side::Auto, Side::Auto),
        edge(6, 2, 5, "", Side::Auto, Side::Auto),
        edge(7, 4, 5, "", Side::Auto, Side::Auto),
        edge(8, 5, 6, "举个例子", Side::Auto, Side::Auto),
        edge(9, 5, 7, "写成代码", Side::Right, Side::Left),
        edge(10, 7, 8, "跑起来", Side::Auto, Side::Auto),
        edge(11, 7, 10, "", Side::Auto, Side::Auto),
        edge(12, 8, 10, "所以", Side::Auto, Side::Auto),
    ];

    let steps = vec![
        vec![n(0)],
        vec![n(1)],
        vec![n(3), n(2), n(4)],
        vec![n(9)],
        vec![n(5)],
        vec![n(6), n(7)],
        vec![n(8)],
        vec![n(10)],
    ];

    Board {
        version: BOARD_VERSION,
        template: TemplateId::Beige,
        nodes,
        frees,
        edges,
        steps,
        step_names: Vec::new(),
        step_notes: Vec::new(),
        chapters: Vec::new(),
        show_progress: false,
        signature: CanvasSignature::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_board_is_valid_and_matches_spec_counts() {
        let board = sample_board();
        assert!(board.validate().is_ok());

        assert_eq!(board.nodes.len(), 11);
        assert_eq!(board.frees.len(), 3);
        assert_eq!(board.edges.len(), 13);
        assert_eq!(board.steps.len(), 8);

        // Verify derived display names.
        assert_eq!(
            board.node(sample_node_id(0)).unwrap().display_name(),
            "AI Agent"
        );
        assert_eq!(
            board.node(sample_node_id(7)).unwrap().display_name(),
            "agent.py"
        );
        assert_eq!(
            board.node(sample_node_id(8)).unwrap().display_name(),
            "zsh"
        );
        assert_eq!(
            board.node(sample_node_id(6)).unwrap().display_name(),
            "举个例子：让它修一个 bug"
        );
    }

    #[test]
    fn sample_board_json_roundtrip() {
        let board = sample_board();
        let json = board.to_json_pretty().unwrap();
        let parsed = Board::from_json_str(&json).unwrap();
        assert_eq!(board, parsed);
    }

    #[test]
    fn guide_board_is_valid_and_roundtrips() {
        for lang in [Lang::Zh, Lang::En] {
            let board = guide_board_for(lang);
            board.validate().expect("guide board must satisfy all invariants");
            assert_eq!(board.nodes.len(), 9);
            assert_eq!(board.steps.len(), 6);
            let json = board.to_json_pretty().unwrap();
            let parsed = Board::from_json_str(&json).unwrap();
            assert_eq!(board, parsed);
        }
    }
}
