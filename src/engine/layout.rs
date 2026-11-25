//! 纯逻辑自动布局引擎（零 GPUI 依赖，配完整单元测试）。
//!
//! 支持 4 种布局模式：
//! - `FlowHorizontal`：按播放步序从左到右排成演示流（默认）；
//! - `FlowVertical`：按播放步序从上到下排成分层流；
//! - `Radial`：第 1 步居中、后续步骤沿 360° 椭圆轨道防重叠扩散；
//! - `Manual`：保留显式坐标，仅补齐缺省宽高与分组框包络。

use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use serde::{Deserialize, Serialize};

use crate::model::{
    Board, FreeContent, FreeId, MarkdownBlock, Node, NodeContent, NodeId, TextSize,
    parse_card_markdown, stat_value_font_size,
};

use super::camera::Rect;

/// 自动布局模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutMode {
    /// 按播放步序从左到右推进，同一步多卡垂直居中堆叠（默认）。
    #[default]
    FlowHorizontal,
    /// 按播放步序从上到下分层，同一步多卡水平居中排列。
    FlowVertical,
    /// 核心步骤居中，其余步骤沿 360° 自适应防重叠椭圆轨道顺时针扩散。
    Radial,
    /// 保留手动坐标（不重排卡片位置，仅按需更新锚定自由元素）。
    Manual,
}

impl LayoutMode {
    pub const ALL: [Self; 4] = [
        Self::FlowHorizontal,
        Self::FlowVertical,
        Self::Radial,
        Self::Manual,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FlowHorizontal => "flow_horizontal",
            Self::FlowVertical => "flow_vertical",
            Self::Radial => "radial",
            Self::Manual => "manual",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::FlowHorizontal => {
                "从左到右叙事流（适合单卡推进、时间线与因果流；合步多卡竖叠，卡片宜精短）"
            }
            Self::FlowVertical => {
                "从上到下分层流（适合架构分层与含多卡合步对比的 16:9 演示，同一步内多卡左右并排、铺满宽屏）"
            }
            Self::Radial => "360° 中心放射扩散（第 1 步居中，适合概念总览、多维特性、对比发散）",
            Self::Manual => "手动坐标（完全保留节点自定义 x/y）",
        }
    }
}

/// 附加的自由元素锚定约束，用于在自动排版后精确贴合目标卡片。
#[derive(Debug, Clone, Default)]
pub struct LayoutAnchors {
    /// 分组框 `free_id -> 被包裹的节点 IDs`。
    pub frame_wraps: Vec<(FreeId, Vec<NodeId>)>,
    /// 自由文字标签锚定：`free_id -> (目标节点, true=上方 / false=下方)`。
    pub label_anchors: Vec<(FreeId, NodeId, bool)>,
    /// 椭圆圈注锚定：`free_id -> 目标节点`。
    pub shape_anchors: Vec<(FreeId, NodeId)>,
}

/// 按卡片类型与内容推荐合理的默认宽度（世界坐标 px）。
pub fn default_node_width(content: &NodeContent) -> f32 {
    match content {
        NodeContent::Text { size, .. } => match size {
            TextSize::S => 360.0,
            TextSize::M => 420.0,
            TextSize::L => 520.0,
        },
        NodeContent::Sticky { .. } => 340.0,
        NodeContent::Image { .. } => 440.0,
        NodeContent::Code {
            code, line_numbers, ..
        } => {
            let max_cols = code
                .lines()
                .map(|line| {
                    line.chars()
                        .map(|c| if c.is_ascii() { 1.0_f32 } else { 1.85_f32 })
                        .sum::<f32>()
                })
                .fold(24.0_f32, f32::max);
            let ln_w = if *line_numbers { 28.0 } else { 0.0 };
            (max_cols * 9.8 + 76.0 + ln_w).clamp(420.0, 620.0).round()
        }
        NodeContent::Stat { value, .. } => {
            let chars = value.trim().chars().count();
            if chars >= 9 { 300.0 } else { 260.0 }
        }
        NodeContent::Bar { .. } => 380.0,
        NodeContent::Stamp { text } => {
            let text_w: f32 = text
                .trim()
                .chars()
                .map(|c| if c.is_ascii() { 10.0_f32 } else { 15.5_f32 })
                .sum();
            (text_w + 42.0).clamp(112.0, 260.0).round()
        }
    }
}

/// Minimum height floor in world pixels for a card's content type (allows compact pill stamps).
pub fn min_node_height_floor(content: &NodeContent) -> f32 {
    match content {
        NodeContent::Stamp { .. } => 36.0,
        _ => 60.0,
    }
}

/// 纯逻辑兜底估算卡片高度（无需 CoreText/GPUI；macOS MCP 运行时可注入 CoreText 精确测高）。
pub fn estimate_node_height(node: &Node, image_dims: Option<(u32, u32)>) -> f32 {
    let min_w = match node.content {
        NodeContent::Stamp { .. } => 80.0,
        _ => 120.0,
    };
    let w = node.w.max(min_w);
    let content_h = match &node.content {
        NodeContent::Text {
            size,
            surface,
            markdown,
            ..
        } => {
            let (base_pad, title_sz, body_sz) = match size {
                TextSize::S => (28.0, 24.0, 15.0),
                TextSize::M => (32.0, 32.0, 18.0),
                TextSize::L => (40.0, 52.0, 20.0),
            };
            let (pad_l, pad_r, pad_y) = surface.paddings(base_pad);
            let inner_w = (w - pad_l - pad_r).max(40.0);
            pad_y * 2.0
                + estimate_markdown_height(markdown, inner_w, title_sz, 1.18, body_sz, 1.55, 14.0, 10.0)
        }
        NodeContent::Sticky { markdown } => {
            let pad = 28.0;
            let inner_w = (w - pad * 2.0).max(40.0);
            pad * 2.0
                + estimate_markdown_height(markdown, inner_w, 26.0, 1.4, 16.0, 1.5, 12.0, 6.0)
        }
        NodeContent::Image {
            frame, markdown, ..
        } => {
            let base_pad = 14.0;
            let (pad_x, top_y, _, _, _) = frame.geometry(base_pad, 14.0, 10.0, false);
            let inner_w = (w - pad_x * 2.0).max(40.0);
            let img_h = match image_dims {
                Some((iw, ih)) if iw > 0 && ih > 0 => {
                    (inner_w * (ih as f32 / iw as f32)).clamp(120.0, 960.0)
                }
                _ => 236.0,
            };
            let caption_w = (inner_w - 12.0).max(40.0);
            let md_h = estimate_markdown_height(
                markdown,
                caption_w,
                18.0,
                1.35,
                14.0,
                1.4,
                5.0,
                4.0,
            );
            let has_caption = md_h > 0.0;
            let (_, _, bottom_pad, _, _) = frame.geometry(base_pad, 14.0, 10.0, has_caption);
            let meta_h = if has_caption { 10.0 + md_h + 4.0 } else { 0.0 };
            top_y + img_h + meta_h + bottom_pad
        }
        NodeContent::Code { code, .. } => {
            let lines = code.split('\n').count().max(1) as f32;
            let line_h = 16.0 * 1.7;
            let box_y = 46.0 + 14.0;
            let box_h = 32.0 + lines * line_h + (lines - 1.0).max(0.0) * 2.0;
            box_y + box_h + 14.0
        }
        NodeContent::Stat { label, value, note } => {
            let pad_x = 26.0;
            let pad_y = 22.0;
            let inner_w = (w - pad_x * 2.0).max(60.0);
            let mut h = pad_y * 2.0;
            if !label.trim().is_empty() {
                h += estimate_wrapped_lines(label.trim(), inner_w, 13.0) * (13.0 * 1.35) + 8.0;
            }
            let val_sz = stat_value_font_size(value, w);
            let val_text = if value.trim().is_empty() { "0" } else { value.trim() };
            h += estimate_wrapped_lines(val_text, inner_w, val_sz) * (val_sz * 1.08);
            if !note.trim().is_empty() {
                h += 10.0 + estimate_wrapped_lines(note.trim(), inner_w, 13.5) * (13.5 * 1.45);
            }
            h
        }
        NodeContent::Bar { title, items } => {
            let pad_x = 24.0;
            let pad_y = 22.0;
            let inner_w = (w - pad_x * 2.0).max(80.0);
            let mut h = pad_y * 2.0;
            if !title.trim().is_empty() {
                h += estimate_wrapped_lines(title.trim(), inner_w, 16.0) * (16.0 * 1.35) + 14.0;
            }
            let rows = items.len().max(1) as f32;
            let row_h = 13.5 * 1.35 + 6.0 + 10.0;
            h += rows * row_h + (rows - 1.0).max(0.0) * 12.0;
            h
        }
        NodeContent::Stamp { text } => {
            let pad_x = 18.0;
            let pad_y = 9.5;
            let inner_w = (w - pad_x * 2.0).max(40.0);
            let label = if text.trim().is_empty() { "STAMP" } else { text.trim() };
            pad_y * 2.0 + estimate_wrapped_lines(label, inner_w, 14.5) * (14.5 * 1.25)
        }
    };
    content_h
        .ceil()
        .max(node.min_h)
        .max(min_node_height_floor(&node.content))
}

#[allow(clippy::too_many_arguments)]
fn estimate_markdown_height(
    markdown: &str,
    inner_w: f32,
    title_sz: f32,
    title_lh: f32,
    body_sz: f32,
    body_lh: f32,
    block_gap: f32,
    list_gap: f32,
) -> f32 {
    let blocks = parse_card_markdown(markdown);
    if blocks.is_empty() {
        return 0.0;
    }
    let mut y = 0.0_f32;
    let mut prev_is_list = false;
    let mut has_prev = false;

    for block in blocks {
        let is_list = matches!(
            block,
            MarkdownBlock::BulletItem { .. }
                | MarkdownBlock::OrderedItem { .. }
                | MarkdownBlock::ChecklistItem { .. }
        );
        if has_prev {
            y += if is_list && prev_is_list {
                list_gap
            } else {
                block_gap
            };
        }

        let h = match block {
            MarkdownBlock::Tag(t) => estimate_wrapped_lines(&t, inner_w, 13.0) * (13.0 * 1.35),
            MarkdownBlock::Heading1(t) => {
                let plain = super::highlight::parse_inline_markup(&t).text;
                estimate_wrapped_lines(&plain, inner_w, title_sz) * (title_sz * title_lh)
            }
            MarkdownBlock::Heading2(t) => {
                let sz = (title_sz * 0.78).max(body_sz + 1.5);
                let plain = super::highlight::parse_inline_markup(&t).text;
                estimate_wrapped_lines(&plain, inner_w, sz) * (sz * title_lh)
            }
            MarkdownBlock::Heading3(t) => {
                let sz = (title_sz * 0.64).max(body_sz + 1.0);
                let plain = super::highlight::parse_inline_markup(&t).text;
                estimate_wrapped_lines(&plain, inner_w, sz) * (sz * title_lh)
            }
            MarkdownBlock::Divider => 8.0,
            MarkdownBlock::Table { headers, rows, .. } => {
                let cols = headers.len().max(1);
                let col_w = ((inner_w - (cols.saturating_sub(1) as f32) * 12.0) / cols as f32)
                    .max(36.0);
                let tbl_font = (body_sz - 1.5).clamp(13.0, 16.5);
                let tbl_lh = tbl_font * 1.4;
                let head_h = headers
                    .iter()
                    .map(|c| estimate_wrapped_lines(c, col_w, tbl_font) * tbl_lh)
                    .fold(tbl_lh, f32::max)
                    + 12.0;
                let mut total = head_h;
                for row in &rows {
                    let rh = row
                        .iter()
                        .map(|c| estimate_wrapped_lines(c, col_w, tbl_font) * tbl_lh)
                        .fold(tbl_lh, f32::max)
                        + 16.0;
                    total += rh;
                }
                total
            }
            MarkdownBlock::Paragraph(t) => {
                estimate_wrapped_lines(&t, inner_w, body_sz) * (body_sz * body_lh)
            }
            MarkdownBlock::BulletItem { indent, text: t }
            | MarkdownBlock::OrderedItem {
                indent, text: t, ..
            }
            | MarkdownBlock::ChecklistItem {
                indent, text: t, ..
            } => {
                let sub_indent = if indent > 0 { 26.0 } else { 0.0 };
                let item_w = (inner_w - sub_indent - 26.0).max(40.0);
                estimate_wrapped_lines(&t, item_w, body_sz) * (body_sz * 1.5)
            }
        };
        y += h;
        has_prev = true;
        prev_is_list = is_list;
    }
    y
}

fn estimate_wrapped_lines(text: &str, max_w: f32, font_sz: f32) -> f32 {
    let mut total = 0.0_f32;
    for raw_line in text.split('\n') {
        let line_w: f32 = raw_line
            .chars()
            .map(|ch| {
                if ch.is_ascii() {
                    font_sz * 0.56
                } else {
                    font_sz * 1.04
                }
            })
            .sum();
        let wraps = (line_w / max_w.max(font_sz)).ceil().max(1.0);
        total += wraps;
    }
    total.max(1.0)
}

/// 从已有画布中自动推断现有分组框所包含的节点（用于 `relayout_board` 保留分组包裹关系）。
pub fn infer_existing_frame_wraps(
    board: &Board,
    heights: &HashMap<NodeId, f32>,
) -> Vec<(FreeId, Vec<NodeId>)> {
    let mut wraps = Vec::new();
    for free in &board.frees {
        let FreeContent::Frame { .. } = &free.content else {
            continue;
        };
        let frame_rect = Rect::new(free.x, free.y, free.w, free.h);
        let inside: Vec<NodeId> = board
            .nodes
            .iter()
            .filter_map(|n| {
                let h = heights.get(&n.id).copied().unwrap_or(n.min_h.max(80.0));
                let center = Rect::new(n.x, n.y, n.w, h).center();
                frame_rect.contains(center).then_some(n.id)
            })
            .collect();
        if !inside.is_empty() {
            wraps.push((free.id, inside));
        }
    }
    wraps
}

/// 对整个 [`Board`] 应用指定的 [`LayoutMode`] 与自由元素锚定，返回排版后各节点的包围盒映射。
pub fn apply_layout<F>(
    board: &mut Board,
    mode: LayoutMode,
    anchors: &LayoutAnchors,
    measure_height: F,
) -> HashMap<NodeId, Rect>
where
    F: Fn(&Node) -> f32,
{
    let heights: HashMap<NodeId, f32> = board
        .nodes
        .iter()
        .map(|n| (n.id, measure_height(n).max(min_node_height_floor(&n.content))))
        .collect();

    if mode != LayoutMode::Manual && !board.nodes.is_empty() {
        let groups = build_step_groups(board);
        match mode {
            LayoutMode::FlowHorizontal => layout_flow_horizontal(board, &groups, &heights, anchors),
            LayoutMode::FlowVertical => layout_flow_vertical(board, &groups, &heights, anchors),
            LayoutMode::Radial => layout_radial(board, &groups, &heights, anchors),
            LayoutMode::Manual => {}
        }
    }

    let node_rects: HashMap<NodeId, Rect> = board
        .nodes
        .iter()
        .map(|n| {
            let h = heights.get(&n.id).copied().unwrap_or(n.min_h.max(80.0));
            (n.id, Rect::new(n.x, n.y, n.w, h))
        })
        .collect();

    apply_free_anchors(board, &node_rects, anchors);
    node_rects
}

/// 将 `board.steps` 整理为非空步骤组，并把未列入步骤的孤立节点补在末尾。
fn build_step_groups(board: &Board) -> Vec<Vec<NodeId>> {
    let valid: HashSet<NodeId> = board.nodes.iter().map(|n| n.id).collect();
    let mut seen = HashSet::new();
    let mut groups: Vec<Vec<NodeId>> = Vec::new();

    for step in &board.steps {
        let clean: Vec<NodeId> = step
            .iter()
            .copied()
            .filter(|id| valid.contains(id) && seen.insert(*id))
            .collect();
        if !clean.is_empty() {
            groups.push(clean);
        }
    }

    let orphans: Vec<NodeId> = board
        .nodes
        .iter()
        .map(|n| n.id)
        .filter(|id| !seen.contains(id))
        .collect();
    if !orphans.is_empty() {
        groups.push(orphans);
    }

    groups
}

fn node_frame_id(node_id: NodeId, anchors: &LayoutAnchors) -> Option<FreeId> {
    anchors
        .frame_wraps
        .iter()
        .find(|(_, ids)| ids.contains(&node_id))
        .map(|(fid, _)| *fid)
}

fn layout_flow_horizontal(
    board: &mut Board,
    groups: &[Vec<NodeId>],
    heights: &HashMap<NodeId, f32>,
    anchors: &LayoutAnchors,
) {
    const BASE_COL_GAP: f32 = 175.0;
    const FRAME_BOUNDARY_EXTRA: f32 = 55.0;
    const ITEM_GAP_Y: f32 = 32.0;
    const GRID_GAP_X: f32 = 44.0;

    let widths: HashMap<NodeId, f32> = board.nodes.iter().map(|n| (n.id, n.w)).collect();
    let mut pos: HashMap<NodeId, (f32, f32)> = HashMap::with_capacity(board.nodes.len());

    let mut cur_x = 0.0_f32;
    let mut prev_frame: Option<FreeId> = None;

    for (col_idx, group) in groups.iter().enumerate() {
        let cur_frame = group.first().and_then(|&id| node_frame_id(id, anchors));
        if col_idx > 0 {
            let extra = if cur_frame != prev_frame && (cur_frame.is_some() || prev_frame.is_some())
            {
                FRAME_BOUNDARY_EXTRA
            } else {
                0.0
            };
            cur_x += BASE_COL_GAP + extra;
        }

        if group.len() >= 4 {
            // Pack 4+ card steps into a compact 2-column grid instead of an unreadable vertical tower.
            let (offsets, bw, _) = pack_two_column_grid(group, &widths, heights, GRID_GAP_X, ITEM_GAP_Y);
            let center_x = cur_x + bw * 0.5;
            for (nid, ox, oy) in offsets {
                pos.insert(nid, ((center_x + ox).round(), oy.round()));
            }
            cur_x += bw;
        } else {
            let col_w = group
                .iter()
                .filter_map(|id| widths.get(id).copied())
                .fold(0.0_f32, f32::max);
            let total_h: f32 = group
                .iter()
                .filter_map(|id| heights.get(id).copied())
                .sum::<f32>()
                + group.len().saturating_sub(1) as f32 * ITEM_GAP_Y;

            let mut cur_y = -total_h * 0.5;
            for &nid in group {
                let nw = widths.get(&nid).copied().unwrap_or(400.0);
                let nh = heights.get(&nid).copied().unwrap_or(180.0);
                let nx = cur_x + (col_w - nw) * 0.5;
                pos.insert(nid, (nx.round(), cur_y.round()));
                cur_y += nh + ITEM_GAP_Y;
            }

            cur_x += col_w;
        }
        prev_frame = cur_frame;
    }

    for node in &mut board.nodes {
        if let Some(&(x, y)) = pos.get(&node.id) {
            node.x = x;
            node.y = y;
        }
    }
}

fn layout_flow_vertical(
    board: &mut Board,
    groups: &[Vec<NodeId>],
    heights: &HashMap<NodeId, f32>,
    anchors: &LayoutAnchors,
) {
    const BASE_ROW_GAP: f32 = 145.0;
    const FRAME_BOUNDARY_EXTRA: f32 = 55.0;
    const ITEM_GAP_X: f32 = 60.0;

    let widths: HashMap<NodeId, f32> = board.nodes.iter().map(|n| (n.id, n.w)).collect();
    let mut pos: HashMap<NodeId, (f32, f32)> = HashMap::with_capacity(board.nodes.len());

    let mut cur_y = 0.0_f32;
    let mut prev_frame: Option<FreeId> = None;

    for (row_idx, group) in groups.iter().enumerate() {
        let cur_frame = group.first().and_then(|&id| node_frame_id(id, anchors));
        if row_idx > 0 {
            let extra = if cur_frame != prev_frame && (cur_frame.is_some() || prev_frame.is_some())
            {
                FRAME_BOUNDARY_EXTRA
            } else {
                0.0
            };
            cur_y += BASE_ROW_GAP + extra;
        }

        let row_h = group
            .iter()
            .filter_map(|id| heights.get(id).copied())
            .fold(0.0_f32, f32::max);
        let total_w: f32 = group
            .iter()
            .filter_map(|id| widths.get(id).copied())
            .sum::<f32>()
            + group.len().saturating_sub(1) as f32 * ITEM_GAP_X;

        let mut cur_x = -total_w * 0.5;
        for &nid in group {
            let nw = widths.get(&nid).copied().unwrap_or(400.0);
            let nh = heights.get(&nid).copied().unwrap_or(180.0);
            let ny = cur_y + (row_h - nh) * 0.5;
            pos.insert(nid, (cur_x.round(), ny.round()));
            cur_x += nw + ITEM_GAP_X;
        }

        cur_y += row_h;
        prev_frame = cur_frame;
    }

    for node in &mut board.nodes {
        if let Some(&(x, y)) = pos.get(&node.id) {
            node.x = x;
            node.y = y;
        }
    }
}

/// 360° 中心放射布局：第 1 步稳居画布中心，其余步骤按顺时针沿防重叠椭圆轨道均匀扩散。
fn layout_radial(
    board: &mut Board,
    groups: &[Vec<NodeId>],
    heights: &HashMap<NodeId, f32>,
    _anchors: &LayoutAnchors,
) {
    if groups.is_empty() {
        return;
    }

    const CLUSTER_GAP: f32 = 38.0;
    const CLEARANCE_MARGIN: f32 = 68.0;

    let widths: HashMap<NodeId, f32> = board.nodes.iter().map(|n| (n.id, n.w)).collect();
    let mut pos: HashMap<NodeId, (f32, f32)> = HashMap::with_capacity(board.nodes.len());

    // 1. 中心核（Step 0）：水平居中排布在 (0, 0)
    let center_group = &groups[0];
    let (center_offsets, center_w, center_h) =
        pack_local_cluster(center_group, &widths, heights, true, CLUSTER_GAP);
    for (nid, ox, oy) in center_offsets {
        pos.insert(nid, (ox.round(), oy.round()));
    }
    let center_rect = Rect::new(-center_w * 0.5, -center_h * 0.5, center_w, center_h);

    let outer = &groups[1..];
    if outer.is_empty() {
        for node in &mut board.nodes {
            if let Some(&(x, y)) = pos.get(&node.id) {
                node.x = x;
                node.y = y;
            }
        }
        return;
    }

    // 2. 为每个外圈步骤计算扇区角度和局部紧凑尺寸
    let k = outer.len();
    struct SectorCluster {
        angle: f32,
        w: f32,
        h: f32,
        offsets: Vec<(NodeId, f32, f32)>,
    }

    let mut sectors: Vec<SectorCluster> = Vec::with_capacity(k);
    for (idx, group) in outer.iter().enumerate() {
        let angle = radial_sector_angle(idx, k);
        // Pick whichever local cluster shape (horizontal row / vertical stack / 2-col grid)
        // maximizes readable scale inside a 16:9 focus viewport.
        let (offsets, bw, bh) = pack_best_16_9_cluster(group, &widths, heights, CLUSTER_GAP);
        sectors.push(SectorCluster {
            angle,
            w: bw,
            h: bh,
            offsets,
        });
    }

    let max_bw = sectors.iter().map(|s| s.w).fold(0.0_f32, f32::max);
    let max_bh = sectors.iter().map(|s| s.h).fold(0.0_f32, f32::max);

    // 初始椭圆轨道半径（轻微横向拉宽，更契合 16:9 演示窗口）
    let mut ry = center_h * 0.5 + max_bh * 0.5 + 140.0;
    let mut rx = (center_w * 0.5 + max_bw * 0.5 + 160.0).max(ry * 1.18);

    // 迭代扩张半径直到所有扇区之间、以及扇区与中心核之间都满足严格安全间距（数学上 0 重叠）
    for _ in 0..36 {
        let rects: Vec<Rect> = sectors
            .iter()
            .map(|sec| {
                let cx = rx * sec.angle.cos();
                let cy = ry * sec.angle.sin();
                Rect::new(cx - sec.w * 0.5, cy - sec.h * 0.5, sec.w, sec.h)
            })
            .collect();

        let mut conflict = false;
        for (i, ri) in rects.iter().enumerate() {
            if rects_too_close(*ri, center_rect, CLEARANCE_MARGIN) {
                conflict = true;
                break;
            }
            for rj in &rects[i + 1..] {
                if rects_too_close(*ri, *rj, CLEARANCE_MARGIN) {
                    conflict = true;
                    break;
                }
            }
            if conflict {
                break;
            }
        }
        if !conflict {
            break;
        }
        rx *= 1.10;
        ry *= 1.10;
    }

    // 3. 写入最终节点坐标
    for sec in &sectors {
        let cx = rx * sec.angle.cos();
        let cy = ry * sec.angle.sin();
        for &(nid, ox, oy) in &sec.offsets {
            pos.insert(nid, ((cx + ox).round(), (cy + oy).round()));
        }
    }

    for node in &mut board.nodes {
        if let Some(&(x, y)) = pos.get(&node.id) {
            node.x = x;
            node.y = y;
        }
    }
}

/// 计算 360° 放射布局下第 `idx / total` 个分支的顺时针极角（弧度）。
fn radial_sector_angle(idx: usize, total: usize) -> f32 {
    match total {
        1 => 0.0,
        2 => {
            if idx == 0 {
                0.0
            } else {
                PI
            }
        }
        4 => -FRAC_PI_4 + (idx as f32) * FRAC_PI_2,
        n => -FRAC_PI_2 + (2.0 * PI) * (idx as f32) / (n as f32),
    }
}

/// Pack a multi-card step into a compact 2-column grid centered at `(0, 0)`.
fn pack_two_column_grid(
    group: &[NodeId],
    widths: &HashMap<NodeId, f32>,
    heights: &HashMap<NodeId, f32>,
    gap_x: f32,
    gap_y: f32,
) -> (Vec<(NodeId, f32, f32)>, f32, f32) {
    let rows = group.len().div_ceil(2);
    let mut col_w = [0.0_f32; 2];
    let mut row_h = vec![0.0_f32; rows];
    for (i, &nid) in group.iter().enumerate() {
        let r = i / 2;
        let c = i % 2;
        col_w[c] = col_w[c].max(widths.get(&nid).copied().unwrap_or(400.0));
        row_h[r] = row_h[r].max(heights.get(&nid).copied().unwrap_or(180.0));
    }
    let total_w = col_w[0] + col_w[1] + gap_x;
    let total_h: f32 = row_h.iter().sum::<f32>() + rows.saturating_sub(1) as f32 * gap_y;

    let mut out = Vec::with_capacity(group.len());
    let mut y = -total_h * 0.5;
    for (r, &rh) in row_h.iter().enumerate() {
        for c in 0..2 {
            let idx = r * 2 + c;
            if let Some(&nid) = group.get(idx) {
                let w = widths.get(&nid).copied().unwrap_or(400.0);
                let h = heights.get(&nid).copied().unwrap_or(180.0);
                let col_x = if c == 0 {
                    -total_w * 0.5
                } else {
                    -total_w * 0.5 + col_w[0] + gap_x
                };
                out.push((nid, col_x + (col_w[c] - w) * 0.5, y + (rh - h) * 0.5));
            }
        }
        y += rh + gap_y;
    }
    (out, total_w, total_h)
}

/// Choose the local cluster shape (horizontal row, vertical column, or 2-col grid for 4+ cards)
/// that yields the largest readable focus scale on a standard 16:9 presentation viewport.
fn pack_best_16_9_cluster(
    group: &[NodeId],
    widths: &HashMap<NodeId, f32>,
    heights: &HashMap<NodeId, f32>,
    gap: f32,
) -> (Vec<(NodeId, f32, f32)>, f32, f32) {
    if group.len() <= 1 {
        return pack_local_cluster(group, widths, heights, true, gap);
    }
    // Reference 16:9 safe focus band (matching `Camera::focus_bounds_with_top_inset` at 1440×810).
    let score = |w: f32, h: f32| (1238.0 / w.max(1.0)).min(716.0 / h.max(1.0));

    let horiz = pack_local_cluster(group, widths, heights, true, gap);
    let vert = pack_local_cluster(group, widths, heights, false, gap);
    let mut best = if score(horiz.1, horiz.2) >= score(vert.1, vert.2) {
        horiz
    } else {
        vert
    };
    if group.len() >= 4 {
        let grid = pack_two_column_grid(group, widths, heights, gap, gap);
        if score(grid.1, grid.2) > score(best.1, best.2) {
            best = grid;
        }
    }
    best
}

/// 将单步内的一组卡片紧凑排成以 `(0, 0)` 为中心的局部包围盒，返回每个节点的左上角偏移 `(id, ox, oy)` 与总宽高。
fn pack_local_cluster(
    group: &[NodeId],
    widths: &HashMap<NodeId, f32>,
    heights: &HashMap<NodeId, f32>,
    horizontal: bool,
    gap: f32,
) -> (Vec<(NodeId, f32, f32)>, f32, f32) {
    if group.len() == 1 {
        let nid = group[0];
        let w = widths.get(&nid).copied().unwrap_or(400.0);
        let h = heights.get(&nid).copied().unwrap_or(180.0);
        return (vec![(nid, -w * 0.5, -h * 0.5)], w, h);
    }

    let mut out = Vec::with_capacity(group.len());
    if horizontal {
        let total_w: f32 = group
            .iter()
            .map(|id| widths.get(id).copied().unwrap_or(400.0))
            .sum::<f32>()
            + (group.len() - 1) as f32 * gap;
        let max_h = group
            .iter()
            .map(|id| heights.get(id).copied().unwrap_or(180.0))
            .fold(0.0_f32, f32::max);
        let mut x = -total_w * 0.5;
        for &nid in group {
            let w = widths.get(&nid).copied().unwrap_or(400.0);
            let h = heights.get(&nid).copied().unwrap_or(180.0);
            out.push((nid, x, -h * 0.5));
            x += w + gap;
        }
        (out, total_w, max_h)
    } else {
        let max_w = group
            .iter()
            .map(|id| widths.get(id).copied().unwrap_or(400.0))
            .fold(0.0_f32, f32::max);
        let total_h: f32 = group
            .iter()
            .map(|id| heights.get(id).copied().unwrap_or(180.0))
            .sum::<f32>()
            + (group.len() - 1) as f32 * gap;
        let mut y = -total_h * 0.5;
        for &nid in group {
            let w = widths.get(&nid).copied().unwrap_or(400.0);
            let h = heights.get(&nid).copied().unwrap_or(180.0);
            out.push((nid, -w * 0.5, y));
            y += h + gap;
        }
        (out, max_w, total_h)
    }
}

fn rects_too_close(a: Rect, b: Rect, margin: f32) -> bool {
    a.x - margin < b.right()
        && a.right() + margin > b.x
        && a.y - margin < b.bottom()
        && a.bottom() + margin > b.y
}

fn apply_free_anchors(
    board: &mut Board,
    node_rects: &HashMap<NodeId, Rect>,
    anchors: &LayoutAnchors,
) {
    const FRAME_PAD_X: f32 = 38.0;
    const FRAME_PAD_TOP: f32 = 48.0;
    const FRAME_PAD_BOTTOM: f32 = 38.0;

    for (fid, target_nodes) in &anchors.frame_wraps {
        let Some(bounds) = Rect::union_all(
            target_nodes
                .iter()
                .filter_map(|nid| node_rects.get(nid).copied()),
        ) else {
            continue;
        };
        if let Some(free) = board.frees.iter_mut().find(|f| f.id == *fid) {
            free.x = (bounds.x - FRAME_PAD_X).round();
            free.y = (bounds.y - FRAME_PAD_TOP).round();
            free.w = (bounds.w + FRAME_PAD_X * 2.0).round();
            free.h = (bounds.h + FRAME_PAD_TOP + FRAME_PAD_BOTTOM).round();
        }
    }

    for &(fid, target_node, above) in &anchors.label_anchors {
        let Some(&nr) = node_rects.get(&target_node) else {
            continue;
        };
        if let Some(free) = board.frees.iter_mut().find(|f| f.id == fid) {
            free.x = nr.x.round();
            free.y = if above {
                (nr.y - 54.0).round()
            } else {
                (nr.bottom() + 24.0).round()
            };
        }
    }

    for &(fid, target_node) in &anchors.shape_anchors {
        let Some(&nr) = node_rects.get(&target_node) else {
            continue;
        };
        if let Some(free) = board.frees.iter_mut().find(|f| f.id == fid) {
            free.x = (nr.x - 28.0).round();
            free.y = (nr.y - 22.0).round();
            free.w = (nr.w + 56.0).round();
            free.h = (nr.h + 44.0).round();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FreeElement, StyleId, TemplateId};

    fn make_text_node(idx: u128, md: &str, size: TextSize) -> Node {
        let content = NodeContent::Text {
            size,
            surface: crate::model::CardSurface::Solid,
            align: crate::model::TextAlign::Left,
            markdown: md.into(),
        };
        let w = default_node_width(&content);
        Node {
            id: NodeId::from_u128(idx),
            x: 0.0,
            y: 0.0,
            w,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content,
        }
    }

    fn assert_no_overlap(rects: &HashMap<NodeId, Rect>) {
        let list: Vec<(NodeId, Rect)> = rects.iter().map(|(&k, &v)| (k, v)).collect();
        for i in 0..list.len() {
            for j in (i + 1)..list.len() {
                let (id_a, a) = list[i];
                let (id_b, b) = list[j];
                let overlap =
                    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y;
                assert!(
                    !overlap,
                    "nodes {id_a} ({a:?}) and {id_b} ({b:?}) must not overlap"
                );
            }
        }
    }

    #[test]
    fn flow_horizontal_and_vertical_layout_steps_cleanly_with_wrapped_frame() {
        let mut board = Board::empty(TemplateId::Beige);
        let n0 = make_text_node(1, "# 开场标题\n一段引导说明", TextSize::L);
        let n1 = make_text_node(2, "# 模块 A\n- 条目 1\n- 条目 2", TextSize::M);
        let n2 = make_text_node(3, "# 模块 B\n- 条目 1\n- 条目 2", TextSize::M);
        let n3 = make_text_node(4, "# 总结", TextSize::M);
        let fid = FreeId::from_u128(100);
        board.nodes = vec![n0.clone(), n1.clone(), n2.clone(), n3.clone()];
        board.frees.push(FreeElement {
            id: fid,
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 100.0,
            group_id: None,
            content: FreeContent::Frame {
                title: "核心模块".into(),
                style: StyleId::default_slot(),
            },
        });
        board.steps = vec![vec![n0.id], vec![n1.id, n2.id], vec![n3.id]];

        let anchors = LayoutAnchors {
            frame_wraps: vec![(fid, vec![n1.id, n2.id])],
            ..Default::default()
        };

        let h_rects = apply_layout(&mut board, LayoutMode::FlowHorizontal, &anchors, |n| {
            estimate_node_height(n, None)
        });
        assert_no_overlap(&h_rects);
        assert!(h_rects[&n0.id].right() < h_rects[&n1.id].x);
        assert!(h_rects[&n1.id].right() < h_rects[&n3.id].x);
        assert!(h_rects[&n1.id].bottom() < h_rects[&n2.id].y);

        // 分组框必须完整包裹 n1 和 n2
        let frame = board.free(fid).unwrap();
        let fr = Rect::new(frame.x, frame.y, frame.w, frame.h);
        assert!(fr.contains(h_rects[&n1.id].center()));
        assert!(fr.contains(h_rects[&n2.id].center()));
        assert!(fr.x < h_rects[&n1.id].x && fr.right() > h_rects[&n1.id].right());

        let v_rects = apply_layout(&mut board, LayoutMode::FlowVertical, &anchors, |n| {
            estimate_node_height(n, None)
        });
        assert_no_overlap(&v_rects);
        assert!(v_rects[&n0.id].bottom() < v_rects[&n1.id].y);
        assert!(v_rects[&n1.id].right() < v_rects[&n2.id].x);
        assert!(v_rects[&n1.id].bottom() < v_rects[&n3.id].y);
    }

    #[test]
    fn radial_360_layout_centers_first_step_and_diffuses_without_overlap() {
        for branch_count in [1usize, 3, 4, 6, 8] {
            let mut board = Board::empty(TemplateId::Beige);
            let center = make_text_node(1, "# 中心主题\n360° 放射发散", TextSize::L);
            let center_id = center.id;
            board.nodes.push(center);
            board.steps.push(vec![center_id]);

            for b in 0..branch_count {
                let id_a = (b as u128 + 2) * 10;
                let node_a = make_text_node(
                    id_a,
                    &format!("# 分支 {}\n1. 要点一\n2. 要点二", b + 1),
                    TextSize::M,
                );
                board.nodes.push(node_a.clone());
                if b == 0 && branch_count >= 4 {
                    // 混合测试一个双卡步骤扇区
                    let node_b = make_text_node(id_a + 1, "# 子要点\n补充说明", TextSize::S);
                    board.nodes.push(node_b.clone());
                    board.steps.push(vec![node_a.id, node_b.id]);
                } else {
                    board.steps.push(vec![node_a.id]);
                }
            }

            let rects = apply_layout(
                &mut board,
                LayoutMode::Radial,
                &LayoutAnchors::default(),
                |n| estimate_node_height(n, None),
            );
            assert_no_overlap(&rects);

            // 中心节点应位于原点 (0, 0) 附近
            let c = rects[&center_id].center();
            assert!(c.x.abs() <= 2.0 && c.y.abs() <= 2.0, "center={c:?}");

            // 当有 >= 4 个分支时，四周四个象限都应出现卡片
            if branch_count >= 4 {
                let outer_centers: Vec<_> = rects
                    .iter()
                    .filter(|(id, _)| **id != center_id)
                    .map(|(_, r)| r.center())
                    .collect();
                assert!(outer_centers.iter().any(|p| p.x > 50.0));
                assert!(outer_centers.iter().any(|p| p.x < -50.0));
                assert!(outer_centers.iter().any(|p| p.y > 50.0));
                assert!(outer_centers.iter().any(|p| p.y < -50.0));
            }
        }
    }
}
