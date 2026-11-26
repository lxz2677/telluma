//! Built-in sample board ("AI Agent 是怎么工作的") for development and tests only.
//!
//! Gated behind `#[cfg(any(test, debug_assertions))]` so it is never compiled into release builds.
//! Content matches `docs/sample-canvas.md`.

use crate::i18n::Lang;

use super::{
    BOARD_VERSION, BarItem, Board, CanvasSignature, CardSurface, Chapter, ChapterId, CodeLang,
    Edge, EdgeId, FreeContent, FreeElement, FreeId, ImageFrame, Node, NodeContent, NodeId,
    ShapeKind, Side, StyleId, TemplateId, TextAlign, TextSize,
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
$ ⌘⏎        # 从第一步开始播放（播时按 P 开隐身提词）
$ ⌥⌘N       # 开关底部演讲讲稿栏（按步写提词）
$ ⌘F        # 轻悬浮画布搜索并飞镜定位
$ ⌥⌘R       # 窗口调为最大 16:9（录屏推荐）
$ ⇧⌘E       # 导出离线 HTML（含翻页笔 / 触屏 / 双屏提词）
$ ⌘\\        # 展开 / 收起左侧播放顺序与章节面板
✓ ⌘/        # 随时呼出完整快捷键总览";

const GUIDE_SHORTCUTS_SH_EN: &str = "\
$ ⌘⏎        # Play from step 1 (press P for Presenter View)
$ ⌥⌘N       # Toggle Speaker Notes bar per step
$ ⌘F        # Floating canvas search & jump
$ ⌥⌘R       # Fit window to max 16:9 (recording)
$ ⇧⌘E       # Export offline HTML (clicker, touch & notes)
$ ⌘\\        # Toggle Play Order & Chapters panel
✓ ⌘/        # View all keyboard shortcuts anytime";

/// Construct the user-facing interactive onboarding guide board in Simplified Chinese.
pub fn guide_board() -> Board {
    guide_board_for(Lang::Zh)
}

/// Construct the localized interactive onboarding guide board (`Telluma 使用指南` / `Telluma User Guide`).
///
/// Designed to be both readable at a glance in edit mode and playable step-by-step (`⌘⏎`) so
/// first-time users learn Telluma's workflow — including surfaces, atomic widgets, isomorphic
/// templates, and speaker notes — by experiencing them directly.
pub fn guide_board_for(lang: Lang) -> Board {
    let n = sample_node_id;

    let (
        md_welcome,
        md_sticky,
        md_step1,
        md_step2,
        md_step3,
        md_play,
        md_templates,
        stat_label,
        stat_value,
        stat_note,
        bar_title,
        bar_items,
        stamp_text,
        code_title,
        code_file,
        code_body,
        md_creator,
        md_cta,
        frame_workflow_title,
        frame_style_title,
        label_text,
        label_w,
        e0,
        e5,
        e7,
        e8,
        e9,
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
按 `→` 或 `空格` 跟着镜头看完；按 `P` 可体验隐藏提词器，按 `Esc` 随时回到编辑。",
            "\
> 第一步 · 建内容
# 卡片、小组件与智能粘贴
1. 按 `T / I / C / S` 建卡，点左侧 **`+`** 加指标、对比条与印章
2. 按 `⌘V` 智能粘贴图片、代码或文本，或直接拖入本地图片
3. `⌘D` / `⌥+拖` 快速克隆，卡片支持**细线 / 无框 / 结论条 / 居中 / 微倾角**",
            "\
> 第二步 · 理结构
# 连线、分区与高效多选
1. 从卡片**四周蓝点**拖出箭头，多选按 `L` 一键连线、按 `G` 合为同一步
2. 按 `Shift + 拖空白` 叠加框选，`⌘G` 锁定成组一起移动
3. 用 **5 色分组框**划分模块，按 `⌘F` 随时搜索并飞镜定位",
            "\
> 第三步 · 排节奏
# 播放顺序、章节与演讲讲稿
1. 按 `⌘\\` 展开**播放顺序**，拖拽重排、合步，双击可改步骤名
2. 点 **+ 章节** 分段开启顶部进度条；右键卡片可**再次聚焦（重访）**
3. 按 `⌥⌘N` 打开底部**讲稿栏**，为每一步写好口播提词",
            "\
> 播放与录屏核心技巧
# 丝滑飞镜 · 隐藏提词 · 自由漫游
1. `→` / `空格` 下一步；随时滚轮缩放、拖拽漫游，双击空白归位
2. 短按 `F` 看全景，长按 `F` 锁存全图直达；点顶部进度条跳章
3. 按 `P` 开**录屏隐身演讲者窗口**；按 `⌥⌘R` 一键调成最大 **16:9**",
            "\
> 换皮肤 · 零重排
# 点右上角调色盘，随时切换画布气质
**暖米纸张** · **工程岩灰** · **画报墨白** 均支持浅 / 深双色，所有卡片与小组件无损同步。",
            "同构视觉主题",
            "3 × 2",
            "浅深双色一键热切",
            "左侧 + 原子小组件",
            vec![
                BarItem {
                    label: "指标大字 Stat".into(),
                    value: 100.0,
                    display: "重点数字".into(),
                },
                BarItem {
                    label: "对比条 Bar".into(),
                    value: 82.0,
                    display: "比例直觉".into(),
                },
                BarItem {
                    label: "印章 Stamp".into(),
                    value: 64.0,
                    display: "结论贴纸".into(),
                },
            ],
            "试切模板",
            "高频快捷键",
            "按 ⌘/ 查看全部",
            GUIDE_SHORTCUTS_SH_ZH,
            "\
> 分享、导出与 AI 协作
# 离线 HTML、署名与内置 MCP
1. 按 `⌘,` 配置频道署名、接入内置 **MCP**，并搭配官方 **Skill** 让 AI 帮你搭画布
2. 标题栏点一下即可重命名，画布与高清封面图**自动保存**
3. 按 `⇧⌘E` 导出单文件离线 **HTML**（支持翻页笔、触屏与按 `P` 双屏提词）",
            "\
> 现在就开始
# 按 ⌘N 新建
# 你的第一张画布
悬停任意工具可看简短提示，随时按 `⌘/` 呼出快捷键总览。",
            "三步上手",
            "风格与原子组件",
            "讲解与录屏",
            140.0,
            "先体验播放",
            "开始讲",
            "换风格",
            "快捷键",
            "导出与 AI",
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
Step through with `→` or `Space`, press `P` to try Presenter View, or `Esc` to edit anytime.",
            "\
> Step 1 · Create
# Cards, widgets & smart paste
1. Press `T / I / C / S`, or click **`+`** for **Stat**, **Bar**, and **Stamp**
2. Press `⌘V` to smart-paste images, code, or text — or drop local photos
3. `⌘D` / `⌥+drag` to clone; switch **Outline / Plain / Callout / Tilt** in the bar",
            "\
> Step 2 · Structure
# Links, frames & fast selection
1. Drag from **blue ports**, or multi-select with `L` (link) and `G` (same step)
2. `Shift + drag` empty space to marquee-select; `⌘G` locks items together
3. Group zones with **5-color frames**, and hit `⌘F` to search & jump",
            "\
> Step 3 · Pace
# Play Order, chapters & notes
1. Press `⌘\\` for **Play Order** — drag to reorder or double-click to rename
2. Add **+ Chapter** for the top progress bar; right-click to **revisit** any card
3. Press `⌥⌘N` to open **Speaker Notes** and script each step",
            "\
> Presenting & Recording
# Smooth camera, hidden notes & roam
1. `→` / `Space` to step; zoom or pan freely anytime, double-click to recenter
2. Tap `F` for overview, hold `F` to jump; click the top chapter bar to skip
3. Press `P` for a **capture-hidden Presenter View**; `⌥⌘R` fits exact **16:9**",
            "\
> Switch Templates · Zero Drift
# Click the top-right palette to restyle
**Warm Paper**, **Slate**, and **Editorial** — each in Light & Dark, syncing every card with zero reflow.",
            "VISUAL THEMES",
            "3 × 2",
            "Light & Dark live switch",
            "Left + Atomic Widgets",
            vec![
                BarItem {
                    label: "Stat".into(),
                    value: 100.0,
                    display: "Hero figure".into(),
                },
                BarItem {
                    label: "Bar".into(),
                    value: 82.0,
                    display: "Clean ratio".into(),
                },
                BarItem {
                    label: "Stamp".into(),
                    value: 64.0,
                    display: "Verdict tag".into(),
                },
            ],
            "TRY TEMPLATES",
            "Key Shortcuts",
            "Press ⌘/ for all",
            GUIDE_SHORTCUTS_SH_EN,
            "\
> Share, Export & AI Workflow
# Offline HTML, Watermark & MCP
1. Press `⌘,` for your watermark, connect built-in **MCP**, and pair the official **Skill**
2. Click the title bar to rename — boards & HD covers **autosave**
3. Press `⇧⌘E` for standalone **HTML** (clicker, touch & `P` presenter sync)",
            "\
> Ready to Start
# Press ⌘N to create
# your first board
Hover any tool for quick tips, or press `⌘/` anytime for all shortcuts.",
            "Quick Start",
            "Templates & Widgets",
            "Present & Record",
            170.0,
            "Try Play Mode",
            "Present",
            "Restyle",
            "Shortcuts",
            "Export & AI",
        ),
    };

    let (step_card_w, step_y1, step_y2, step_y3, frame_y, frame_w, frame_h) = match lang {
        Lang::Zh => (500.0, -165.0, 200.0, 565.0, -220.0, 570.0, 1165.0),
        Lang::En => (520.0, -180.0, 205.0, 590.0, -235.0, 590.0, 1215.0),
    };
    let col3_x = if lang == Lang::En { 1230.0 } else { 1210.0 };
    let col4_x = col3_x + 700.0;
    let col5_x = col4_x + 755.0;
    let col6_x = col5_x + 700.0;

    let nodes = vec![
        // 0: Welcome title card
        Node {
            id: n(0),
            x: -240.0,
            y: -115.0,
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
            x: -165.0,
            y: 275.0,
            w: 405.0,
            min_h: 205.0,
            rotation: -2.0,
            style: StyleId::sticky(),
            group_id: None,
            content: NodeContent::Sticky {
                markdown: md_sticky.into(),
            },
        },
        // 2: Step 1 — Create cards & widgets
        Node {
            id: n(2),
            x: 495.0,
            y: step_y1,
            w: step_card_w,
            min_h: 250.0,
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
        // 3: Step 2 — Connect, frames & selection
        Node {
            id: n(3),
            x: 495.0,
            y: step_y2,
            w: step_card_w,
            min_h: 250.0,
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
        // 4: Step 3 — Order, chapters & speaker notes
        Node {
            id: n(4),
            x: 495.0,
            y: step_y3,
            w: step_card_w,
            min_h: 250.0,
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
        // 5: Dark core card — Playback, Presenter View & recording tips
        Node {
            id: n(5),
            x: col3_x,
            y: 150.0,
            w: 500.0,
            min_h: 275.0,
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
            x: col5_x,
            y: -105.0,
            w: 510.0,
            min_h: 265.0,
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
        // 7: Creator details — Signature, autosave, HTML export & MCP
        Node {
            id: n(7),
            x: col5_x,
            y: 325.0,
            w: 510.0,
            min_h: 265.0,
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
        // 8: Accent closing CTA card (center-aligned showcase)
        Node {
            id: n(8),
            x: col6_x,
            y: 150.0,
            w: 480.0,
            min_h: 250.0,
            rotation: 0.0,
            style: StyleId::accent(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::L,
                surface: CardSurface::Solid,
                align: TextAlign::Center,
                markdown: md_cta.into(),
            },
        },
        // 9: Callout strip — 3 isomorphic templates & Light/Dark switch
        Node {
            id: n(9),
            x: col4_x,
            y: -15.0,
            w: 550.0,
            min_h: 195.0,
            rotation: 0.0,
            style: StyleId::accent(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: CardSurface::Callout,
                align: TextAlign::Left,
                markdown: md_templates.into(),
            },
        },
        // 10: Stat atomic widget — 3 × 2 visual themes
        Node {
            id: n(10),
            x: col4_x,
            y: 235.0,
            w: 230.0,
            min_h: 185.0,
            rotation: 0.0,
            style: StyleId::sky(),
            group_id: None,
            content: NodeContent::Stat {
                label: stat_label.into(),
                value: stat_value.into(),
                note: stat_note.into(),
            },
        },
        // 11: Bar atomic widget — left + mini widgets showcase
        Node {
            id: n(11),
            x: col4_x + 260.0,
            y: 235.0,
            w: 290.0,
            min_h: 260.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Bar {
                title: bar_title.into(),
                items: bar_items,
            },
        },
        // 12: Stamp atomic widget — playful tilted badge
        Node {
            id: n(12),
            x: col4_x + 25.0,
            y: 460.0,
            w: 180.0,
            min_h: 52.0,
            rotation: -4.0,
            style: StyleId::accent(),
            group_id: None,
            content: NodeContent::Stamp {
                text: stamp_text.into(),
            },
        },
    ];

    let frees = vec![
        // Grouping frame wrapping the 3 workflow cards
        FreeElement {
            id: sample_free_id(100),
            x: 460.0,
            y: frame_y,
            w: frame_w,
            h: frame_h,
            group_id: None,
            content: FreeContent::Frame {
                title: frame_workflow_title.into(),
                style: StyleId::default_slot(),
            },
        },
        // Subtle floating label above the dark playback card
        FreeElement {
            id: sample_free_id(101),
            x: col3_x,
            y: 96.0,
            w: label_w,
            h: 24.0,
            group_id: None,
            content: FreeContent::Label {
                text: label_text.into(),
            },
        },
        // Semantic tinted frame wrapping the templates & atomic widgets showcase
        FreeElement {
            id: sample_free_id(102),
            x: col4_x - 35.0,
            y: -75.0,
            w: 620.0,
            h: 635.0,
            group_id: None,
            content: FreeContent::Frame {
                title: frame_style_title.into(),
                style: StyleId::sky(),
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
        edge(7, 5, 9, e7, Side::Right, Side::Left),
        edge(8, 9, 6, e8, Side::Right, Side::Left),
        edge(9, 11, 7, e9, Side::Right, Side::Left),
        edge(10, 6, 8, "", Side::Right, Side::Left),
        edge(11, 7, 8, "", Side::Right, Side::Left),
    ];

    let steps = vec![
        vec![n(0)],
        vec![n(1)],
        vec![n(2), n(3), n(4)],
        vec![n(5)],
        vec![n(9), n(10), n(11), n(12)],
        vec![n(6), n(7)],
        vec![n(8)],
    ];

    let (step_names, step_notes, chapters) = match lang {
        Lang::Zh => (
            vec![
                "欢迎开场".into(),
                "体验播放".into(),
                "建内容 · 理结构 · 排节奏".into(),
                "播放、提词与录屏".into(),
                "多模板与原子小组件".into(),
                "快捷键、导出与 MCP".into(),
                "开始创作".into(),
            ],
            vec![
                "欢迎来到 Telluma！你看到的这段提词，就是在编辑态按 ⌥⌘N 写好的演讲讲稿——录屏时演讲者窗口会自动隐身。".into(),
                "按 → 或空格一步步推进，按 P 随时开关演讲者窗口，随时按 Esc 回到画布自由编辑。".into(),
                "三张核心卡合在同一步同屏揭示。最常用的效率键：L 连线、G 同一步、⌘G 锁定成组、⌘F 搜索定位。".into(),
                "播放时也支持随时滚轮/双指缩放与拖拽漫游，双击空白丝滑归位；多屏按 P 会自动在副屏打开完整双画面提词器。".into(),
                "切回编辑态点右上角调色盘：暖米纸张、工程岩灰、画报墨白三套同构模板一键切换，卡片与小组件零排版漂移。".into(),
                "导出为离线 HTML 后可在任意浏览器、平板或手机讲课（同样支持按 P 双屏提词）；打开设置 ⌘, 接通 MCP 并装上官方 Skill，就能让 AI 帮你排二维画布。".into(),
                "指南看完啦！按 Esc 退回编辑，再按 ⌘N 创建你的第一张画布。".into(),
            ],
            vec![
                Chapter {
                    id: sample_chapter_id(0),
                    title: "快速认识".into(),
                    start_step: 0,
                },
                Chapter {
                    id: sample_chapter_id(1),
                    title: "创作与演示".into(),
                    start_step: 2,
                },
                Chapter {
                    id: sample_chapter_id(2),
                    title: "模板与组件".into(),
                    start_step: 4,
                },
                Chapter {
                    id: sample_chapter_id(3),
                    title: "效率与导出".into(),
                    start_step: 5,
                },
            ],
        ),
        Lang::En => (
            vec![
                "Welcome".into(),
                "Playable Guide".into(),
                "Create, Structure & Pace".into(),
                "Present & Record".into(),
                "Templates & Widgets".into(),
                "Shortcuts, Export & AI".into(),
                "Get Started".into(),
            ],
            vec![
                "Welcome to Telluma! You're reading live Speaker Notes (⌥⌘N in edit mode) inside a Presenter Window that stays hidden from screen recordings.".into(),
                "Use → or Space to advance, press P anytime to toggle Presenter View, or hit Esc to jump back into editing.".into(),
                "These three cards reveal together as one step. Handy shortcuts to remember: L to link, G to group steps, ⌘G to lock items, and ⌘F to search.".into(),
                "Even while presenting, you can freely zoom or pan to inspect details — double-click empty space to glide right back on track.".into(),
                "Back in edit mode, click the top-right palette to hot-switch Warm Paper, Slate, and Editorial in Light or Dark with zero layout drift.".into(),
                "Export standalone HTML for any browser or tablet (including P presenter sync), or open Settings (⌘,) to connect MCP and pair the official Skill for AI authoring.".into(),
                "That's the tour! Press Esc to leave playback, then hit ⌘N to start your first canvas.".into(),
            ],
            vec![
                Chapter {
                    id: sample_chapter_id(0),
                    title: "Overview".into(),
                    start_step: 0,
                },
                Chapter {
                    id: sample_chapter_id(1),
                    title: "Build & Present".into(),
                    start_step: 2,
                },
                Chapter {
                    id: sample_chapter_id(2),
                    title: "Templates & Widgets".into(),
                    start_step: 4,
                },
                Chapter {
                    id: sample_chapter_id(3),
                    title: "Export & Start".into(),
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
        step_notes,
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
            assert_eq!(board.nodes.len(), 13);
            assert_eq!(board.steps.len(), 7);
            assert_eq!(board.step_notes.len(), 7);
            let json = board.to_json_pretty().unwrap();
            let parsed = Board::from_json_str(&json).unwrap();
            assert_eq!(board, parsed);
        }
    }
}
