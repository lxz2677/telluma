//! Default element factories, align/distribute deltas, lock-group helpers, and smart paste classifier.

use super::*;

// =============================================================================
// Spec-compliant default element factories (`docs/edit-mode.md:52-62`)
// =============================================================================

/// Create a new [`Node`] with spec defaults for a node creation [`EditTool`].
///
/// When `center_on_anchor` is `true`, centers the card on `anchor_world`; when `false`
/// (drag-from-port "New & Connect"), places the card's top edge `30px` above `anchor_world`.
pub fn default_node_for_tool(
    tool: EditTool,
    anchor_world: Point2,
    center_on_anchor: bool,
) -> Option<Node> {
    let (w, min_h, rotation, style, content) = match tool {
        EditTool::Text => (
            400.0,
            160.0,
            0.0,
            StyleId::default_slot(),
            NodeContent::Text {
                size: TextSize::M,
                surface: crate::model::CardSurface::Solid,
                align: crate::model::TextAlign::Left,
                markdown: "# 新的要点".into(),
            },
        ),
        EditTool::Image => (
            420.0,
            260.0,
            0.0,
            StyleId::default_slot(),
            NodeContent::Image {
                asset: None,
                markdown: "# 图片说明".into(),
                crop: None,
                frame: crate::model::ImageFrame::None,
            },
        ),
        EditTool::Video => {
            return Some(default_video_node(anchor_world, center_on_anchor));
        }
        EditTool::Code => (
            460.0,
            160.0,
            0.0,
            StyleId::dark(),
            NodeContent::Code {
                lang: CodeLang::Python,
                code: "print(\"hello\")".into(),
                title: "代码".into(),
                file: "main.py".into(),
                line_numbers: true,
            },
        ),
        EditTool::Sticky => (
            300.0,
            180.0,
            -2.0,
            StyleId::sticky(),
            NodeContent::Sticky {
                markdown: "# 写点什么…".into(),
            },
        ),
        EditTool::Stat => (
            260.0,
            0.0,
            0.0,
            StyleId::default_slot(),
            NodeContent::Stat {
                label: "核心指标".into(),
                value: "120 FPS".into(),
                note: "原生 GPU 渲染".into(),
            },
        ),
        EditTool::Bar => (
            380.0,
            0.0,
            0.0,
            StyleId::default_slot(),
            NodeContent::Bar {
                title: "方案对比".into(),
                items: vec![
                    crate::model::BarItem {
                        label: "方案 A".into(),
                        value: 92.0,
                        display: "92%".into(),
                    },
                    crate::model::BarItem {
                        label: "方案 B".into(),
                        value: 64.0,
                        display: "64%".into(),
                    },
                    crate::model::BarItem {
                        label: "方案 C".into(),
                        value: 38.0,
                        display: "38%".into(),
                    },
                ],
            },
        ),
        EditTool::Stamp => (
            156.0,
            0.0,
            -4.0,
            StyleId::accent(),
            NodeContent::Stamp {
                text: "核心结论".into(),
            },
        ),
        _ => return None,
    };

    let center_h = if min_h > 0.0 {
        min_h
    } else {
        match tool {
            EditTool::Stat => 148.0,
            EditTool::Bar => 196.0,
            EditTool::Stamp => 40.0,
            _ => 160.0,
        }
    };

    let x = anchor_world.x - w * 0.5;
    let y = if center_on_anchor {
        anchor_world.y - center_h * 0.5
    } else {
        anchor_world.y - 30.0
    };

    Some(Node {
        id: NodeId::new(),
        x,
        y,
        w,
        min_h,
        rotation,
        style,
        group_id: None,
        content,
    })
}

/// Create a new default `Video` [`Node`] (`w = 560.0`, `frame = Seamless`, `playback = Hold`,
/// `muted = true`) centered on or placed below `anchor_world`.
pub fn default_video_node(anchor_world: Point2, center_on_anchor: bool) -> Node {
    let w = 560.0;
    let center_h = 315.0; // 16:9 default placeholder height
    let x = anchor_world.x - w * 0.5;
    let y = if center_on_anchor {
        anchor_world.y - center_h * 0.5
    } else {
        anchor_world.y - 30.0
    };
    Node {
        id: NodeId::new(),
        x,
        y,
        w,
        min_h: 0.0,
        rotation: 0.0,
        style: StyleId::default_slot(),
        group_id: None,
        content: NodeContent::Video {
            asset: None,
            poster: None,
            duration_ms: 0,
            frame: crate::model::VideoFrame::Seamless,
            playback: crate::model::VideoPlayback::Hold,
            speed: crate::model::VideoSpeed::X1,
            trim_start_ms: 0,
            trim_end_ms: 0,
            muted: true,
            markdown: String::new(),
        },
    }
}

/// Create a new [`FreeElement`] with spec defaults for `Label`, `Frame`, or `Shape` tools.
pub fn default_free_for_tool(tool: EditTool, anchor_world: Point2) -> Option<FreeElement> {
    let (w, h, content) = match tool {
        EditTool::Label => (
            140.0,
            44.0,
            FreeContent::Label {
                text: "纯文字".into(),
            },
        ),
        EditTool::Frame => (
            520.0,
            360.0,
            FreeContent::Frame {
                title: "分组".into(),
                style: StyleId::default_slot(),
            },
        ),
        EditTool::Shape => (
            200.0,
            120.0,
            FreeContent::Shape {
                shape: ShapeKind::Ellipse,
            },
        ),
        _ => return None,
    };

    Some(FreeElement {
        id: FreeId::new(),
        x: anchor_world.x - w * 0.5,
        y: anchor_world.y - h * 0.5,
        w,
        h,
        group_id: None,
        content,
    })
}

/// Alignment axis for arranging 2+ selected canvas elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignAxis {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
}

/// Equal-spacing distribution axis for arranging 3+ selected canvas elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistributeAxis {
    Horizontal,
    Vertical,
}

/// Compute per-item `(dx, dy)` world offsets to align `items` along `axis`.
pub fn compute_align_deltas(
    items: &[(Selectable, Rect)],
    axis: AlignAxis,
) -> Vec<(Selectable, f32, f32)> {
    if items.len() < 2 {
        return Vec::new();
    }
    let min_x = items.iter().map(|(_, r)| r.x).fold(f32::INFINITY, f32::min);
    let max_r = items
        .iter()
        .map(|(_, r)| r.right())
        .fold(f32::NEG_INFINITY, f32::max);
    let min_y = items.iter().map(|(_, r)| r.y).fold(f32::INFINITY, f32::min);
    let max_b = items
        .iter()
        .map(|(_, r)| r.bottom())
        .fold(f32::NEG_INFINITY, f32::max);
    let mid_x = (min_x + max_r) * 0.5;
    let mid_y = (min_y + max_b) * 0.5;

    items
        .iter()
        .filter_map(|&(item, r)| {
            let (dx, dy) = match axis {
                AlignAxis::Left => (min_x - r.x, 0.0),
                AlignAxis::CenterH => (mid_x - (r.x + r.w * 0.5), 0.0),
                AlignAxis::Right => (max_r - r.right(), 0.0),
                AlignAxis::Top => (0.0, min_y - r.y),
                AlignAxis::CenterV => (0.0, mid_y - (r.y + r.h * 0.5)),
                AlignAxis::Bottom => (0.0, max_b - r.bottom()),
            };
            if dx.abs() > 0.01 || dy.abs() > 0.01 {
                Some((item, dx.round(), dy.round()))
            } else {
                None
            }
        })
        .collect()
}

/// Compute per-item `(dx, dy)` world offsets to equalize spacing between 3+ selected elements,
/// keeping the two outermost items anchored in place.
pub fn compute_distribute_deltas(
    items: &[(Selectable, Rect)],
    axis: DistributeAxis,
) -> Vec<(Selectable, f32, f32)> {
    if items.len() < 3 {
        return Vec::new();
    }
    let mut sorted = items.to_vec();
    match axis {
        DistributeAxis::Horizontal => {
            sorted.sort_by(|a, b| {
                a.1.x
                    .partial_cmp(&b.1.x)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let first = sorted[0].1;
            let last = sorted[sorted.len() - 1].1;
            let total_span = last.right() - first.x;
            let total_w: f32 = sorted.iter().map(|(_, r)| r.w).sum();
            let gap = (total_span - total_w) / (sorted.len() - 1) as f32;

            let mut cursor = first.x;
            let mut deltas = Vec::new();
            for &(item, r) in &sorted {
                let dx = (cursor - r.x).round();
                if dx.abs() > 0.01 {
                    deltas.push((item, dx, 0.0));
                }
                cursor += r.w + gap;
            }
            deltas
        }
        DistributeAxis::Vertical => {
            sorted.sort_by(|a, b| {
                a.1.y
                    .partial_cmp(&b.1.y)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let first = sorted[0].1;
            let last = sorted[sorted.len() - 1].1;
            let total_span = last.bottom() - first.y;
            let total_h: f32 = sorted.iter().map(|(_, r)| r.h).sum();
            let gap = (total_span - total_h) / (sorted.len() - 1) as f32;

            let mut cursor = first.y;
            let mut deltas = Vec::new();
            for &(item, r) in &sorted {
                let dy = (cursor - r.y).round();
                if dy.abs() > 0.01 {
                    deltas.push((item, 0.0, dy));
                }
                cursor += r.h + gap;
            }
            deltas
        }
    }
}

/// Return all canvas items belonging to the same lock-group as `item` (or just `[item]` if unlocked).
pub fn expand_item_group(board: &Board, item: Selectable) -> Vec<Selectable> {
    let gid = match item {
        Selectable::Node(id) => board.node(id).and_then(|n| n.group_id),
        Selectable::Free(id) => board.free(id).and_then(|f| f.group_id),
    };
    let Some(gid) = gid else {
        return vec![item];
    };
    let (nodes, frees) = board.group_members(gid);
    let mut out = Vec::with_capacity(nodes.len() + frees.len());
    // Put clicked `item` first so selection ordering stays predictable.
    out.push(item);
    for nid in nodes {
        let s = Selectable::Node(nid);
        if s != item {
            out.push(s);
        }
    }
    for fid in frees {
        let s = Selectable::Free(fid);
        if s != item {
            out.push(s);
        }
    }
    out
}

/// If all selected items (`len >= 2`) share one identical lock-group ID, return `Some(group_id)`.
pub fn selection_shared_group(board: &Board, selected: &[Selectable]) -> Option<uuid::Uuid> {
    if selected.len() < 2 {
        return None;
    }
    let mut shared: Option<uuid::Uuid> = None;
    for &item in selected {
        let gid = match item {
            Selectable::Node(id) => board.node(id).and_then(|n| n.group_id),
            Selectable::Free(id) => board.free(id).and_then(|f| f.group_id),
        }?;
        match shared {
            None => shared = Some(gid),
            Some(existing) if existing == gid => {}
            Some(_) => return None,
        }
    }
    shared
}

/// Classification result for pasted clipboard text (`⌘V`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PastedTextKind {
    Code { lang: CodeLang, code: String },
    Text { markdown: String },
}

/// Supported local image file extensions for drag-and-drop and file picker import.
pub fn is_supported_image_extension(ext: &str) -> bool {
    matches!(
        ext.trim().trim_start_matches('.').to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tif" | "tiff" | "svg"
    )
}

/// Supported local video file extensions for drag-and-drop and file picker import.
pub fn is_supported_video_extension(ext: &str) -> bool {
    matches!(
        ext.trim().trim_start_matches('.').to_ascii_lowercase().as_str(),
        "mp4" | "mov" | "m4v"
    )
}

/// Return `true` when `path` has a supported video extension (`.mp4`, `.mov`, `.m4v`).
pub fn is_supported_video_path(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(is_supported_video_extension)
}

/// Compute a balanced initial world card width (~`560.0` for landscape, narrower for vertical clips)
/// from a video's natural display pixel dimensions.
pub fn recommended_video_card_width(video_w: u32, video_h: u32) -> f32 {
    if video_w == 0 || video_h == 0 {
        return 560.0;
    }
    let aspect = video_w as f32 / video_h as f32;
    if aspect >= 1.0 {
        560.0
    } else {
        (480.0 * aspect).clamp(240.0, 560.0).round()
    }
}

/// Format a video duration in milliseconds cleanly for compact edit-mode preview badges
/// (e.g. `6000 -> "6.0s"`, `84_000 -> "1:24"`, `0 -> ""`).
pub fn format_video_duration(duration_ms: u32) -> String {
    if duration_ms == 0 {
        return String::new();
    }
    if duration_ms < 60_000 {
        let secs = (duration_ms as f32 / 1000.0).max(0.1);
        format!("{secs:.1}s")
    } else {
        let total_secs = (duration_ms as f32 / 1000.0).round() as u32;
        format!("{}:{:02}", total_secs / 60, total_secs % 60)
    }
}

/// Compute aspect-ratio-preserving centered `(offset_x, offset_y, draw_w, draw_h)` fitting an
/// `img_w × img_h` image cleanly inside a `box_w × box_h` frame without distortion or clipping.
pub fn aspect_fit_rect(box_w: f32, box_h: f32, img_w: f32, img_h: f32) -> (f32, f32, f32, f32) {
    if box_w <= 0.0 || box_h <= 0.0 || img_w <= 0.0 || img_h <= 0.0 {
        return (0.0, 0.0, box_w.max(0.0), box_h.max(0.0));
    }
    let scale = (box_w / img_w).min(box_h / img_h);
    let draw_w = img_w * scale;
    let draw_h = img_h * scale;
    ((box_w - draw_w) * 0.5, (box_h - draw_h) * 0.5, draw_w, draw_h)
}

/// Classify clipboard text as either a [`CodeLang`] code snippet or Markdown text card content.
pub fn classify_pasted_text(raw: &str) -> PastedTextKind {
    let trimmed = raw.trim_matches(|c| c == '\r' || c == '\n');
    let trimmed_all = raw.trim();
    if trimmed_all.is_empty() {
        return PastedTextKind::Text {
            markdown: String::new(),
        };
    }

    // 1. Explicit Markdown fenced code block (```lang ... ```).
    if let Some(rest) = trimmed_all.strip_prefix("```")
        && let Some(first_nl) = rest.find('\n')
    {
        let lang_hint = rest[..first_nl].trim();
        let after_header = &rest[first_nl + 1..];
        if let Some(body) = after_header.strip_suffix("```") {
            let code = body.trim_end_matches(['\r', '\n']).to_string();
            let lang = parse_code_lang_hint(lang_hint).unwrap_or_else(|| detect_code_lang(&code));
            return PastedTextKind::Code { lang, code };
        }
    }

    // 2. Valid JSON object/array (single-line or multi-line).
    if ((trimmed_all.starts_with('{') && trimmed_all.ends_with('}'))
        || (trimmed_all.starts_with('[') && trimmed_all.ends_with(']')))
        && trimmed_all.len() >= 4
        && serde_json::from_str::<serde_json::Value>(trimmed_all).is_ok()
    {
        return PastedTextKind::Code {
            lang: CodeLang::Json,
            code: trimmed.to_string(),
        };
    }

    // 3. Heuristic detection for multi-line or strongly code-like snippets.
    let non_empty_lines: Vec<&str> = trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if looks_like_code(&non_empty_lines) {
        return PastedTextKind::Code {
            lang: detect_code_lang(trimmed),
            code: trimmed.to_string(),
        };
    }

    // 4. Plain text / Markdown card formatting.
    let first = non_empty_lines.first().copied().unwrap_or("");
    let already_markdown = first.starts_with('#')
        || first.starts_with('>')
        || first.starts_with("- ")
        || first.starts_with("* ")
        || (first.len() >= 3
            && first.as_bytes()[0].is_ascii_digit()
            && first.contains(". "));
    let markdown = if already_markdown {
        trimmed.to_string()
    } else if non_empty_lines.len() == 1 && first.chars().count() <= 48 {
        format!("# {first}")
    } else {
        let mut lines = trimmed.lines();
        let head = lines.next().unwrap_or("").trim();
        let rest: Vec<&str> = lines.collect();
        if head.chars().count() <= 42 && !rest.is_empty() {
            format!("# {head}\n{}", rest.join("\n"))
        } else {
            trimmed.to_string()
        }
    };
    PastedTextKind::Text { markdown }
}

fn parse_code_lang_hint(hint: &str) -> Option<CodeLang> {
    match hint.to_ascii_lowercase().as_str() {
        "py" | "python" => Some(CodeLang::Python),
        "ts" | "tsx" | "typescript" => Some(CodeLang::TypeScript),
        "js" | "jsx" | "javascript" => Some(CodeLang::JavaScript),
        "rs" | "rust" => Some(CodeLang::Rust),
        "sh" | "bash" | "zsh" | "shell" => Some(CodeLang::Shell),
        "json" => Some(CodeLang::Json),
        _ => None,
    }
}

fn looks_like_code(lines: &[&str]) -> bool {
    if lines.is_empty() {
        return false;
    }
    if lines[0].starts_with("#!/") {
        return true;
    }
    let mut score = 0usize;
    let mut semi_or_brace = 0usize;
    for &line in lines {
        if line.starts_with("fn ")
            || line.starts_with("pub fn ")
            || line.starts_with("struct ")
            || line.starts_with("impl ")
            || line.starts_with("use ")
            || line.starts_with("def ")
            || line.starts_with("async def ")
            || line.starts_with("class ")
            || line.starts_with("import ")
            || line.starts_with("from ")
            || line.starts_with("export ")
            || line.starts_with("const ")
            || line.starts_with("let ")
            || line.starts_with("function ")
            || line.starts_with("interface ")
            || line.starts_with("type ")
            || line.starts_with("return ")
            || line.starts_with("$ ")
        {
            score += 2;
        }
        if line.ends_with(';') || line.ends_with('{') || line == "}" || line == "};" {
            semi_or_brace += 1;
        }
        if line.contains("=>") || line.contains("::") || line.contains("->") {
            score += 1;
        }
    }
    if semi_or_brace >= 2 {
        score += 2;
    }
    (lines.len() >= 2 && score >= 3) || score >= 4
}

fn detect_code_lang(code: &str) -> CodeLang {
    if code.contains("fn ") || code.contains("impl ") || code.contains("pub struct ") || code.contains("println!") {
        return CodeLang::Rust;
    }
    if code.contains("def ") || code.contains("elif ") || code.contains("import ") && !code.contains(';') {
        return CodeLang::Python;
    }
    if code.contains("interface ") || code.contains(": string") || code.contains(": number") || code.contains(": boolean") {
        return CodeLang::TypeScript;
    }
    if code.contains("const ") || code.contains("function ") || code.contains("=>") || code.contains("console.log") {
        return CodeLang::JavaScript;
    }
    if code.starts_with("#!/") || code.lines().any(|l| l.trim_start().starts_with("$ ")) {
        return CodeLang::Shell;
    }
    CodeLang::Python
}

