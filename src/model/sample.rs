//! Built-in sample board ("AI Agent 是怎么工作的") for development and tests only.
//!
//! Gated behind `#[cfg(any(test, debug_assertions))]` so it is never compiled into release builds.
//! Content matches `docs/sample-canvas.md`.

use super::{
    BOARD_VERSION, Board, CanvasSignature, CodeLang, Edge, EdgeId, FreeContent, FreeElement,
    FreeId, Node, NodeContent, NodeId, ShapeKind, Side, StyleId, TemplateId, TextSize,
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
            content: NodeContent::Text {
                size: TextSize::L,
                tag: String::new(),
                title: "AI Agent\n是怎么工作的？".into(),
                body: "从一个问题开始，拆成三块，再拼回去。".into(),
                items: Vec::new(),
                breaks: Vec::new(),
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
            content: NodeContent::Sticky {
                tag: "先问一个问题".into(),
                title: "聊天机器人只会回答，Agent 为什么能把事做完？".into(),
            },
        },
        // 2: Brain card (line-by-line reveal)
        Node {
            id: n(2),
            x: 530.0,
            y: 390.0,
            w: 400.0,
            min_h: 250.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            content: NodeContent::Text {
                size: TextSize::M,
                tag: "大脑".into(),
                title: "大模型负责「想」".into(),
                body: String::new(),
                items: vec![
                    "**理解**你的目标".into(),
                    "把大任务拆成小步骤".into(),
                    "决定下一步用哪个工具".into(),
                ],
                breaks: vec![1, 2],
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
            content: NodeContent::Text {
                size: TextSize::M,
                tag: "手脚".into(),
                title: "工具负责「做」".into(),
                body: "模型通过 `tool_use` 调用外部能力：".into(),
                items: vec![
                    "搜索网页".into(),
                    "读写文件".into(),
                    "运行代码".into(),
                    "调用 API".into(),
                ],
                breaks: Vec::new(),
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
            content: NodeContent::Text {
                size: TextSize::S,
                tag: "记忆".into(),
                title: "上下文负责「记」".into(),
                body: "把每一步的**结果**记下来，下一轮还能接着用。".into(),
                items: Vec::new(),
                breaks: Vec::new(),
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
            content: NodeContent::Text {
                size: TextSize::M,
                tag: "核心 · 循环".into(),
                title: "思考 → 行动 → 观察".into(),
                body: "一直转，直到目标完成。".into(),
                items: vec![
                    "**思考**：下一步做什么".into(),
                    "**行动**：调用一个工具".into(),
                    "**观察**：看结果对不对".into(),
                ],
                breaks: Vec::new(),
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
            content: NodeContent::Image {
                asset: None,
                crop: None,
                caption: "举个例子：让它修一个 bug".into(),
                sub: "读报错 → 改代码 → 跑测试 → 再看结果".into(),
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
            content: NodeContent::Code {
                lang: CodeLang::Python,
                code: AGENT_PY.into(),
                title: "写成代码，就这么几行".into(),
                file: "agent.py".into(),
                line_numbers: true,
                breaks: Vec::new(),
            },
        },
        // 8: Shell output code block (line-by-line reveal)
        Node {
            id: n(8),
            x: 2400.0,
            y: 540.0,
            w: 520.0,
            min_h: 230.0,
            rotation: 0.0,
            style: StyleId::dark(),
            content: NodeContent::Code {
                lang: CodeLang::Shell,
                code: ZSH_LOG.into(),
                title: "终端".into(),
                file: "zsh".into(),
                line_numbers: false,
                breaks: vec![1, 2, 3],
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
            content: NodeContent::Code {
                lang: CodeLang::TypeScript,
                code: TOOLS_TS.into(),
                title: "一个工具长这样".into(),
                file: "tools.ts".into(),
                line_numbers: false,
                breaks: Vec::new(),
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
            content: NodeContent::Text {
                size: TextSize::M,
                tag: "一句话总结".into(),
                title: "Agent =\n模型 + 工具 + 循环".into(),
                body: String::new(),
                items: Vec::new(),
                breaks: Vec::new(),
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
            content: FreeContent::Frame {
                title: "Agent 的三块拼图".into(),
            },
        },
        FreeElement {
            id: sample_free_id(101),
            x: 1562.0,
            y: 368.0,
            w: 110.0,
            h: 44.0,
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

        // Step 2 (index 2): tools + brain (breaks = [1, 2]) + memory => 2 extra presses.
        assert_eq!(board.step_presses(2), 2);
        // Step 6 (index 6): zsh (4 lines, breaks = [1, 2, 3]) => 3 extra presses.
        assert_eq!(board.step_presses(6), 3);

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
}
