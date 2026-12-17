//! 纯逻辑自动布局引擎（零 GPUI 依赖，配完整单元测试）。
//!
//! 支持 6 种布局模式：
//! - `StoryMap`：导演级二维无限画布漫游（支持每步相对锚点、8 方位落位、步内构图与自动避碰）；
//! - `ChapterMap`：全自动二维章节/蛇形地图（按章节分区折行并带自然错落，全景天然贴合 16:9）；
//! - `FlowHorizontal`：按播放步序从左到右排成演示流（默认，向后兼容）；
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
    /// 导演级二维画布漫游：支持每步相对锚点（`from`）、8 方位（`dir`）与步内构图（`arrange`），自动防重叠。
    StoryMap,
    /// 全自动二维章节/蛇形地图：按章节或每 3–4 步折返成区，全景天然接近 16:9。
    ChapterMap,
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
    pub const ALL: [Self; 6] = [
        Self::StoryMap,
        Self::ChapterMap,
        Self::FlowHorizontal,
        Self::FlowVertical,
        Self::Radial,
        Self::Manual,
    ];

    /// 支持在 `relayout_board` 中一键重排的全部自动布局模式（不含 `Manual`）。
    pub const AUTO_ALL: [Self; 5] = [
        Self::StoryMap,
        Self::ChapterMap,
        Self::FlowHorizontal,
        Self::FlowVertical,
        Self::Radial,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StoryMap => "story_map",
            Self::ChapterMap => "chapter_map",
            Self::FlowHorizontal => "flow_horizontal",
            Self::FlowVertical => "flow_vertical",
            Self::Radial => "radial",
            Self::Manual => "manual",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::StoryMap => {
                "二维无限画布漫游（推荐默认：支持按步指定相对锚点 from、8 方位 dir 与步内构图 arrange，省略时按连线与章节自动分支走位并 0 重叠）"
            }
            Self::ChapterMap => {
                "全自动二维章节地图（零配置适合 6–20 步长画布与一键重排：按章节或每 3–4 步蛇形折返分区，全景贴合 16:9 且换章自带飞镜感）"
            }
            Self::FlowHorizontal => {
                "从左到右线性叙事流（适合 3–5 步短流程、时间线与单卡推进）"
            }
            Self::FlowVertical => {
                "从上到下分层流（适合 3–6 步架构分层与上下因果对比，同一步多卡横排、4+ 卡自动 2 列网格）"
            }
            Self::Radial => "360° 中心放射扩散（第 1 步居中，适合 1 个核心 + 3–6 个并列支柱的概念总览）",
            Self::Manual => "手动坐标（完全保留节点自定义 x/y）",
        }
    }
}

/// 单步内多张卡片的局部构图配方（适用于全部自动布局模式）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepArrange {
    /// 自动选择契合当前布局模式与 16:9 视口的最佳局部排布。
    #[default]
    Auto,
    /// 水平一字并排（适合左右对照、2–3 步流程）。
    Row,
    /// 垂直居中堆叠（适合宽大截图在上 + 横向结论条在下）。
    Column,
    /// 左 1 主卡 + 右侧其余卡竖叠（1+N 杂志感非对称构图，首卡为主角）。
    HeroLeft,
    /// 左侧副卡竖叠 + 右 1 主卡（与 hero_left 左右镜像交替，首卡仍为主角）。
    HeroRight,
    /// 上方 1 张横跨主卡/大图 + 下方其余卡水平并排（产品培训与组件展示利器）。
    HeroTop,
    /// 紧凑 2 列网格（适合 4 张卡片的功能矩阵或要点网格）。
    Grid,
}

impl StepArrange {
    pub const ALL: [Self; 7] = [
        Self::Auto,
        Self::Row,
        Self::Column,
        Self::HeroLeft,
        Self::HeroRight,
        Self::HeroTop,
        Self::Grid,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Row => "row",
            Self::Column => "column",
            Self::HeroLeft => "hero_left",
            Self::HeroRight => "hero_right",
            Self::HeroTop => "hero_top",
            Self::Grid => "grid",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Auto => "自动按当前模式与 16:9 视口比例选择最清晰排布",
            Self::Row => "水平并排（适合左右对比、2–3 步并列流程）",
            Self::Column => "上下堆叠（适合宽大图在上 + 说明/结论条在下）",
            Self::HeroLeft => "左大右叠（第 1 张为主卡居左，其余副卡在右侧竖排）",
            Self::HeroRight => "左叠右大（副卡在左侧竖排，第 1 张主卡居右，便于左右交替）",
            Self::HeroTop => "上大下排（第 1 张横跨主卡/截图居上，其余卡片在下方水平并排）",
            Self::Grid => "2 列紧凑网格（适合 4 张卡片的功能矩阵）",
        }
    }
}

/// `story_map` 模式下，当前步骤相对锚点步骤的 8 个二维落位方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepDirection {
    Right,
    Left,
    Below,
    Above,
    BelowRight,
    AboveRight,
    BelowLeft,
    AboveLeft,
}

impl StepDirection {
    pub const ALL: [Self; 8] = [
        Self::Right,
        Self::Left,
        Self::Below,
        Self::Above,
        Self::BelowRight,
        Self::AboveRight,
        Self::BelowLeft,
        Self::AboveLeft,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Left => "left",
            Self::Below => "below",
            Self::Above => "above",
            Self::BelowRight => "below_right",
            Self::AboveRight => "above_right",
            Self::BelowLeft => "below_left",
            Self::AboveLeft => "above_left",
        }
    }
}

/// 单个播放步骤的可选布局导演指令（与 `board.steps` 索引 1:1 对齐）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StepLayoutSpec {
    /// 该步内部的卡片构图方式（全部自动布局模式均生效）。
    pub arrange: StepArrange,
    /// `story_map` 模式下相对锚定的前置步骤 0-based 索引（省略时自动衔接上一步或连线父步骤）。
    pub from_step: Option<usize>,
    /// `story_map` 模式下相对锚点步骤的放置方向（省略时按分支/章节自动选择二维走位）。
    pub dir: Option<StepDirection>,
}

/// 附加的自由元素锚定与单步布局约束，用于在自动排版后精确贴合目标卡片。
#[derive(Debug, Clone, Default)]
pub struct LayoutAnchors {
    /// 分组框 `free_id -> 被包裹的节点 IDs`。
    pub frame_wraps: Vec<(FreeId, Vec<NodeId>)>,
    /// 自由文字标签锚定：`free_id -> (目标节点, true=上方 / false=下方)`。
    pub label_anchors: Vec<(FreeId, NodeId, bool)>,
    /// 椭圆圈注锚定：`free_id -> 目标节点`。
    pub shape_anchors: Vec<(FreeId, NodeId)>,
    /// 可选：与 `board.steps` 对齐的单步构图与相对落位指令。
    pub step_specs: Vec<StepLayoutSpec>,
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
        NodeContent::Video { .. } => 560.0,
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

/// 结合图片真实宽高比推荐默认卡片宽度（世界坐标 px）。
///
/// 宽屏界面截图（宽高比 ≥ 1.55）默认放宽至 `600px`，避免与 `420px` 文本卡并排时被压成呆板的 50/50 均分；
/// 竖屏手机截图（宽高比 ≤ 0.78）适度收窄至 `380px`，防止纵向过高。
pub fn default_node_width_with_image(
    content: &NodeContent,
    image_dims: Option<(u32, u32)>,
) -> f32 {
    match content {
        NodeContent::Image { .. } => match image_dims {
            Some((iw, ih)) if iw > 0 && ih > 0 => {
                let aspect = iw as f32 / ih as f32;
                if aspect >= 1.55 {
                    600.0
                } else if aspect >= 1.30 {
                    540.0
                } else if aspect <= 0.78 {
                    380.0
                } else {
                    460.0
                }
            }
            _ => default_node_width(content),
        },
        NodeContent::Video { .. } => match image_dims {
            Some((iw, ih)) => super::editor::recommended_video_card_width(iw, ih),
            None => super::editor::recommended_video_card_width(0, 0),
        },
        _ => default_node_width(content),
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
        NodeContent::Video {
            frame, markdown, ..
        } => {
            let base_pad = 14.0;
            let (pad_x, top_y, _, _, _) = frame.geometry(base_pad, 14.0, 10.0, false);
            let inner_w = (w - pad_x * 2.0).max(40.0);
            let media_h = match image_dims {
                Some((iw, ih)) if iw > 0 && ih > 0 => {
                    (inner_w * (ih as f32 / iw as f32)).clamp(120.0, 960.0)
                }
                _ => (inner_w * 9.0 / 16.0).clamp(160.0, 420.0),
            };
            if matches!(frame, crate::model::VideoFrame::Seamless) {
                media_h
            } else {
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
                top_y + media_h + meta_h + bottom_pad
            }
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

/// 排版分组：记录原始 `board.steps` 索引（孤立补齐节点为 `None`）以及首次在本步出现的节点列表。
struct StepGroup {
    orig_step_idx: Option<usize>,
    nodes: Vec<NodeId>,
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
            LayoutMode::StoryMap => layout_story_map(board, &groups, &heights, anchors),
            LayoutMode::ChapterMap => layout_chapter_map(board, &groups, &heights, anchors),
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

/// 将 `board.steps` 整理为非空步骤组（保留原始步序索引以对齐 `step_specs`），并把未列入步骤的孤立节点补在末尾。
fn build_step_groups(board: &Board) -> Vec<StepGroup> {
    let valid: HashSet<NodeId> = board.nodes.iter().map(|n| n.id).collect();
    let mut seen = HashSet::new();
    let mut groups: Vec<StepGroup> = Vec::new();

    for (step_idx, step) in board.steps.iter().enumerate() {
        let clean: Vec<NodeId> = step
            .iter()
            .copied()
            .filter(|id| valid.contains(id) && seen.insert(*id))
            .collect();
        if !clean.is_empty() {
            groups.push(StepGroup {
                orig_step_idx: Some(step_idx),
                nodes: clean,
            });
        }
    }

    let orphans: Vec<NodeId> = board
        .nodes
        .iter()
        .map(|n| n.id)
        .filter(|id| !seen.contains(id))
        .collect();
    if !orphans.is_empty() {
        groups.push(StepGroup {
            orig_step_idx: None,
            nodes: orphans,
        });
    }

    groups
}

fn step_spec_for_group(group: &StepGroup, anchors: &LayoutAnchors) -> StepLayoutSpec {
    group
        .orig_step_idx
        .and_then(|idx| anchors.step_specs.get(idx).copied())
        .unwrap_or_default()
}

fn node_frame_id(node_id: NodeId, anchors: &LayoutAnchors) -> Option<FreeId> {
    anchors
        .frame_wraps
        .iter()
        .find(|(_, ids)| ids.contains(&node_id))
        .map(|(fid, _)| *fid)
}

fn group_frame_id(group: &StepGroup, anchors: &LayoutAnchors) -> Option<FreeId> {
    group
        .nodes
        .first()
        .and_then(|&id| node_frame_id(id, anchors))
}

/// 当 `StepArrange::Auto` 时，按所在主布局模式的默认策略选择步内构图。
#[derive(Debug, Clone, Copy)]
enum AutoArrangePolicy {
    /// 横向主轴：2–3 卡竖叠，4+ 卡 2 列网格。
    VerticalOrGrid,
    /// 纵向主轴：2–3 卡横排，4+ 卡 2 列网格。
    HorizontalOrGrid,
    /// 始终水平一行（如 radial 中心核）。
    HorizontalRow,
    /// 二维 16:9 最佳缩放自动优选（在行/列/左主/上主/网格间择优）。
    Best16x9,
}

/// 按指定 `StepArrange` 将单步内的一组卡片排成以 `(0, 0)` 为中心的局部紧凑包围盒。
fn pack_step_group(
    nodes: &[NodeId],
    arrange: StepArrange,
    auto_policy: AutoArrangePolicy,
    widths: &HashMap<NodeId, f32>,
    heights: &HashMap<NodeId, f32>,
    row_gap_x: f32,
) -> (Vec<(NodeId, f32, f32)>, f32, f32) {
    const ITEM_GAP_Y: f32 = 32.0;
    const HERO_GAP_X: f32 = 48.0;
    const HERO_SIDE_GAP_Y: f32 = 28.0;
    const HERO_TOP_GAP_Y: f32 = 34.0;
    const GRID_GAP_X: f32 = 44.0;

    if nodes.len() <= 1 {
        return pack_local_cluster(nodes, widths, heights, true, row_gap_x);
    }

    match arrange {
        StepArrange::Row => pack_local_cluster(nodes, widths, heights, true, row_gap_x),
        StepArrange::Column => pack_local_cluster(nodes, widths, heights, false, ITEM_GAP_Y),
        StepArrange::HeroLeft => {
            pack_hero_side(nodes, widths, heights, true, HERO_GAP_X, HERO_SIDE_GAP_Y)
        }
        StepArrange::HeroRight => {
            pack_hero_side(nodes, widths, heights, false, HERO_GAP_X, HERO_SIDE_GAP_Y)
        }
        StepArrange::HeroTop => {
            pack_hero_top(nodes, widths, heights, row_gap_x.min(44.0), HERO_TOP_GAP_Y)
        }
        StepArrange::Grid => {
            pack_two_column_grid(nodes, widths, heights, GRID_GAP_X, ITEM_GAP_Y)
        }
        StepArrange::Auto => match auto_policy {
            AutoArrangePolicy::VerticalOrGrid => {
                if nodes.len() >= 4 {
                    pack_two_column_grid(nodes, widths, heights, GRID_GAP_X, ITEM_GAP_Y)
                } else {
                    pack_local_cluster(nodes, widths, heights, false, ITEM_GAP_Y)
                }
            }
            AutoArrangePolicy::HorizontalOrGrid => {
                if nodes.len() >= 4 {
                    pack_two_column_grid(nodes, widths, heights, GRID_GAP_X, ITEM_GAP_Y)
                } else {
                    pack_local_cluster(nodes, widths, heights, true, row_gap_x)
                }
            }
            AutoArrangePolicy::HorizontalRow => {
                pack_local_cluster(nodes, widths, heights, true, row_gap_x)
            }
            AutoArrangePolicy::Best16x9 => {
                pack_best_16_9_cluster(nodes, widths, heights, row_gap_x.min(44.0))
            }
        },
    }
}

fn layout_flow_horizontal(
    board: &mut Board,
    groups: &[StepGroup],
    heights: &HashMap<NodeId, f32>,
    anchors: &LayoutAnchors,
) {
    const BASE_COL_GAP: f32 = 175.0;
    const FRAME_BOUNDARY_EXTRA: f32 = 55.0;
    const ROW_GAP_X: f32 = 44.0;

    let widths: HashMap<NodeId, f32> = board.nodes.iter().map(|n| (n.id, n.w)).collect();
    let mut pos: HashMap<NodeId, (f32, f32)> = HashMap::with_capacity(board.nodes.len());

    let mut cur_x = 0.0_f32;
    let mut prev_frame: Option<FreeId> = None;

    for (col_idx, group) in groups.iter().enumerate() {
        let cur_frame = group_frame_id(group, anchors);
        if col_idx > 0 {
            let extra = if cur_frame != prev_frame && (cur_frame.is_some() || prev_frame.is_some())
            {
                FRAME_BOUNDARY_EXTRA
            } else {
                0.0
            };
            cur_x += BASE_COL_GAP + extra;
        }

        let arrange = step_spec_for_group(group, anchors).arrange;
        let (offsets, bw, _) = pack_step_group(
            &group.nodes,
            arrange,
            AutoArrangePolicy::VerticalOrGrid,
            &widths,
            heights,
            ROW_GAP_X,
        );
        let center_x = cur_x + bw * 0.5;
        for (nid, ox, oy) in offsets {
            pos.insert(nid, ((center_x + ox).round(), oy.round()));
        }
        cur_x += bw;
        prev_frame = cur_frame;
    }

    commit_positions(board, &pos);
}

fn layout_flow_vertical(
    board: &mut Board,
    groups: &[StepGroup],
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
        let cur_frame = group_frame_id(group, anchors);
        if row_idx > 0 {
            let extra = if cur_frame != prev_frame && (cur_frame.is_some() || prev_frame.is_some())
            {
                FRAME_BOUNDARY_EXTRA
            } else {
                0.0
            };
            cur_y += BASE_ROW_GAP + extra;
        }

        let arrange = step_spec_for_group(group, anchors).arrange;
        let (offsets, _, bh) = pack_step_group(
            &group.nodes,
            arrange,
            AutoArrangePolicy::HorizontalOrGrid,
            &widths,
            heights,
            ITEM_GAP_X,
        );
        let center_y = cur_y + bh * 0.5;
        for (nid, ox, oy) in offsets {
            pos.insert(nid, (ox.round(), (center_y + oy).round()));
        }

        cur_y += bh;
        prev_frame = cur_frame;
    }

    commit_positions(board, &pos);
}

/// 360° 中心放射布局：第 1 步稳居画布中心，其余步骤按顺时针沿防重叠椭圆轨道均匀扩散。
fn layout_radial(
    board: &mut Board,
    groups: &[StepGroup],
    heights: &HashMap<NodeId, f32>,
    anchors: &LayoutAnchors,
) {
    if groups.is_empty() {
        return;
    }

    const CLUSTER_GAP: f32 = 38.0;
    const CLEARANCE_MARGIN: f32 = 68.0;

    let widths: HashMap<NodeId, f32> = board.nodes.iter().map(|n| (n.id, n.w)).collect();
    let mut pos: HashMap<NodeId, (f32, f32)> = HashMap::with_capacity(board.nodes.len());

    // 1. 中心核（Step 0）：默认水平居中排布在 (0, 0)，也尊重显式 arrange
    let center_group = &groups[0];
    let center_arrange = step_spec_for_group(center_group, anchors).arrange;
    let (center_offsets, center_w, center_h) = pack_step_group(
        &center_group.nodes,
        center_arrange,
        AutoArrangePolicy::HorizontalRow,
        &widths,
        heights,
        CLUSTER_GAP,
    );
    for (nid, ox, oy) in center_offsets {
        pos.insert(nid, (ox.round(), oy.round()));
    }
    let center_rect = Rect::new(-center_w * 0.5, -center_h * 0.5, center_w, center_h);

    let outer = &groups[1..];
    if outer.is_empty() {
        commit_positions(board, &pos);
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
        let arrange = step_spec_for_group(group, anchors).arrange;
        let (offsets, bw, bh) = pack_step_group(
            &group.nodes,
            arrange,
            AutoArrangePolicy::Best16x9,
            &widths,
            heights,
            CLUSTER_GAP,
        );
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

    commit_positions(board, &pos);
}

/// 归属章节查询：返回每个原始 `step_idx` 所属的章节序号（若存在有效章节）。
fn chapter_index_for_step(board: &Board, orig_step_idx: usize) -> Option<usize> {
    if board.chapters.is_empty() {
        return None;
    }
    let mut starts: Vec<usize> = board
        .chapters
        .iter()
        .map(|c| c.start_step)
        .filter(|&s| s < board.steps.len())
        .collect();
    starts.sort_unstable();
    starts.dedup();
    if starts.is_empty() {
        return None;
    }
    let mut found = None;
    for (ci, &st) in starts.iter().enumerate() {
        if orig_step_idx >= st {
            found = Some(ci);
        } else {
            break;
        }
    }
    found
}

/// 把一串连续组索引均衡拆分成每段最多 `max_per_row` 项的子行（如 5→[3,2]，6→[3,3]，7→[4,3]）。
fn split_balanced_chunks(indices: &[usize], max_per_row: usize) -> Vec<Vec<usize>> {
    let n = indices.len();
    if n <= max_per_row {
        return vec![indices.to_vec()];
    }
    let rows = n.div_ceil(max_per_row);
    let base = n / rows;
    let rem = n % rows;
    let mut out = Vec::with_capacity(rows);
    let mut start = 0;
    for r in 0..rows {
        let len = base + usize::from(r < rem);
        out.push(indices[start..start + len].to_vec());
        start += len;
    }
    out
}

/// 全自动二维章节/蛇形地图布局：
/// - 有 2 个以上有效章节时，按章节独立成带（超长章自动均衡折行）并以更宽章间距区分领地；
/// - 无章节时按每 3–4 步自动折返成 S 型漫游路径，保证全景天然贴合 16:9 且相邻连线短而清晰；
/// - 未被分组框锁平的连续步骤带轻度自然纵错落，摆脱机械 Excel 直线感。
fn layout_chapter_map(
    board: &mut Board,
    groups: &[StepGroup],
    heights: &HashMap<NodeId, f32>,
    anchors: &LayoutAnchors,
) {
    if groups.is_empty() {
        return;
    }

    const COL_GAP: f32 = 175.0;
    const FRAME_BOUNDARY_EXTRA: f32 = 70.0;
    const INTRA_ROW_GAP: f32 = 165.0;
    const CHAPTER_ROW_GAP: f32 = 250.0;
    const FRAME_PAD_TOP: f32 = 48.0;
    const FRAME_PAD_BOTTOM: f32 = 38.0;
    const WAVE_Y: f32 = 36.0;

    let widths: HashMap<NodeId, f32> = board.nodes.iter().map(|n| (n.id, n.w)).collect();
    let mut pos: HashMap<NodeId, (f32, f32)> = HashMap::with_capacity(board.nodes.len());

    // 1. 为每个步骤组生成局部 16:9 紧凑块
    struct PackedGroup {
        offsets: Vec<(NodeId, f32, f32)>,
        w: f32,
        h: f32,
        frame: Option<FreeId>,
    }

    let packed: Vec<PackedGroup> = groups
        .iter()
        .map(|g| {
            let arrange = step_spec_for_group(g, anchors).arrange;
            let (offsets, w, h) = pack_step_group(
                &g.nodes,
                arrange,
                AutoArrangePolicy::Best16x9,
                &widths,
                heights,
                44.0,
            );
            PackedGroup {
                offsets,
                w,
                h,
                frame: group_frame_id(g, anchors),
            }
        })
        .collect();

    // 2. 按章节（或默认 3–4 步/行）切分出二维行带
    struct Band {
        group_indices: Vec<usize>,
        is_new_chapter: bool,
    }

    let mut chapter_chunks: Vec<(Option<usize>, Vec<usize>)> = Vec::new();
    for (gi, g) in groups.iter().enumerate() {
        let ch = g
            .orig_step_idx
            .and_then(|s| chapter_index_for_step(board, s));
        if let Some(last) = chapter_chunks.last_mut()
            && last.0 == ch
        {
            last.1.push(gi);
        } else {
            chapter_chunks.push((ch, vec![gi]));
        }
    }

    let has_multi_chapters = chapter_chunks.len() >= 2
        && chapter_chunks.iter().any(|(ch, _)| ch.is_some());

    let mut bands: Vec<Band> = Vec::new();
    if has_multi_chapters {
        for (chunk_idx, (_, indices)) in chapter_chunks.into_iter().enumerate() {
            for (sub_idx, sub) in split_balanced_chunks(&indices, 4).into_iter().enumerate() {
                bands.push(Band {
                    group_indices: sub,
                    is_new_chapter: chunk_idx > 0 && sub_idx == 0,
                });
            }
        }
    } else {
        let all: Vec<usize> = (0..groups.len()).collect();
        for sub in split_balanced_chunks(&all, 4) {
            bands.push(Band {
                group_indices: sub,
                is_new_chapter: false,
            });
        }
    }

    // 3. 蛇形（S 型）逐带排布：奇数带从右向左推进步骤，让换带连线短而自然且步内阅读仍保持左→右
    let mut cur_y = 0.0_f32;
    for (band_idx, band) in bands.iter().enumerate() {
        if band_idx > 0 {
            cur_y += if band.is_new_chapter {
                CHAPTER_ROW_GAP
            } else {
                INTRA_ROW_GAP
            };
        }

        let reversed = band_idx % 2 == 1;
        let ordered: Vec<usize> = if reversed {
            band.group_indices.iter().rev().copied().collect()
        } else {
            band.group_indices.clone()
        };

        // 计算行内横向间距与总宽
        let mut x_cursor = 0.0_f32;
        let mut center_xs: Vec<f32> = Vec::with_capacity(ordered.len());
        let mut prev_frame: Option<FreeId> = None;
        for (pos_i, &gi) in ordered.iter().enumerate() {
            let pg = &packed[gi];
            if pos_i > 0 {
                let extra = if pg.frame != prev_frame
                    && (pg.frame.is_some() || prev_frame.is_some())
                {
                    FRAME_BOUNDARY_EXTRA
                } else {
                    0.0
                };
                x_cursor += COL_GAP + extra;
            }
            center_xs.push(x_cursor + pg.w * 0.5);
            x_cursor += pg.w;
            prev_frame = pg.frame;
        }
        let total_w = x_cursor;
        let shift_x = -total_w * 0.5;

        // 轻度纵错落：至少 3 步且未同框时加入 ±WAVE_Y 呼吸感
        let apply_wave = ordered.len() >= 3;
        let mut min_rel_y = f32::INFINITY;
        let mut max_rel_y = f32::NEG_INFINITY;
        let mut rel_ys: Vec<f32> = Vec::with_capacity(ordered.len());

        for (pos_i, &gi) in ordered.iter().enumerate() {
            let pg = &packed[gi];
            let shares_frame = pg.frame.is_some()
                && ordered
                    .iter()
                    .enumerate()
                    .any(|(j, &gj)| j != pos_i && packed[gj].frame == pg.frame);
            let dy = if apply_wave && !shares_frame {
                if (pos_i + band_idx) % 2 == 0 {
                    -WAVE_Y
                } else {
                    WAVE_Y
                }
            } else {
                0.0
            };
            rel_ys.push(dy);
            let top_pad = if pg.frame.is_some() { FRAME_PAD_TOP } else { 0.0 };
            let bot_pad = if pg.frame.is_some() { FRAME_PAD_BOTTOM } else { 0.0 };
            min_rel_y = min_rel_y.min(dy - pg.h * 0.5 - top_pad);
            max_rel_y = max_rel_y.max(dy + pg.h * 0.5 + bot_pad);
        }

        let band_base_y = cur_y - min_rel_y;
        for (pos_i, &gi) in ordered.iter().enumerate() {
            let cx = center_xs[pos_i] + shift_x;
            let cy = band_base_y + rel_ys[pos_i];
            for &(nid, ox, oy) in &packed[gi].offsets {
                pos.insert(nid, ((cx + ox).round(), (cy + oy).round()));
            }
        }

        cur_y = band_base_y + max_rel_y;
    }

    commit_positions(board, &pos);
}

/// 导演级二维无限画布布局（`story_map`）：
/// - 每一步可声明相对锚点步骤（`from_step`）、8 方位（`dir`）与步内构图（`arrange`）；
/// - 省略方位时自动依据连线拓扑分支（fan-out）、章节边界与节奏转折排出二维空间路线；
/// - 采用单调方向推开算法保证全部步骤与分组框数学级 0 重叠。
fn layout_story_map(
    board: &mut Board,
    groups: &[StepGroup],
    heights: &HashMap<NodeId, f32>,
    anchors: &LayoutAnchors,
) {
    if groups.is_empty() {
        return;
    }

    const GAP_X: f32 = 185.0;
    const GAP_Y: f32 = 160.0;
    const FRAME_EXTRA_GAP: f32 = 64.0;
    const CLEAR_X: f32 = 95.0;
    const CLEAR_Y: f32 = 85.0;
    const FRAME_PAD_X: f32 = 42.0;
    const FRAME_PAD_TOP: f32 = 52.0;
    const FRAME_PAD_BOTTOM: f32 = 42.0;

    let widths: HashMap<NodeId, f32> = board.nodes.iter().map(|n| (n.id, n.w)).collect();
    let node_is_sticky: HashMap<NodeId, bool> = board
        .nodes
        .iter()
        .map(|n| (n.id, matches!(n.content, NodeContent::Sticky { .. })))
        .collect();
    let mut pos: HashMap<NodeId, (f32, f32)> = HashMap::with_capacity(board.nodes.len());
    let mut placed_node_rects: HashMap<NodeId, Rect> = HashMap::with_capacity(board.nodes.len());
    let mut placed_boxes: Vec<(Rect, Option<FreeId>)> = Vec::with_capacity(groups.len());
    let mut group_rects: Vec<Rect> = Vec::with_capacity(groups.len());

    // 记录每个节点最早所属的原始步序，供连线父步骤推断使用
    let mut node_first_step: HashMap<NodeId, usize> = HashMap::new();
    for (s_idx, step) in board.steps.iter().enumerate() {
        for &nid in step {
            node_first_step.entry(nid).or_insert(s_idx);
        }
    }

    // 每个锚点步骤已分出的分支数，用于在未显式指定 dir 时自动扇形展开
    let mut branch_counts: HashMap<usize, usize> = HashMap::new();
    let mut right_streak = 0usize;

    let step_union_rect = |orig_step: usize, node_map: &HashMap<NodeId, Rect>| -> Option<Rect> {
        let step_nodes = board.steps.get(orig_step)?;
        Rect::union_all(step_nodes.iter().filter_map(|id| node_map.get(id).copied()))
    };

    for (gi, group) in groups.iter().enumerate() {
        let spec = step_spec_for_group(group, anchors);
        let cur_frame = group_frame_id(group, anchors);
        let (offsets, bw, bh) = pack_step_group(
            &group.nodes,
            spec.arrange,
            AutoArrangePolicy::Best16x9,
            &widths,
            heights,
            44.0,
        );

        let placed_rect = if gi == 0 {
            Rect::new(-bw * 0.5, -bh * 0.5, bw, bh)
        } else {
            // 1. 解析锚点步骤与锚点矩形（支持显式 from_step、连线父步骤、或紧邻上一步含复访步骤）
            let prev_orig = group
                .orig_step_idx
                .and_then(|s| s.checked_sub(1))
                .filter(|&ps| step_union_rect(ps, &placed_node_rects).is_some());

            let (anchor_step_key, anchor_rect, anchor_frame) =
                if let Some(explicit_from) = spec.from_step
                    && let Some(r) = step_union_rect(explicit_from, &placed_node_rects)
                {
                    let af = board
                        .steps
                        .get(explicit_from)
                        .and_then(|s| s.first())
                        .and_then(|&id| node_frame_id(id, anchors));
                    (explicit_from, r, af)
                } else if spec.dir.is_some() {
                    if let Some(ps) = prev_orig
                        && let Some(r) = step_union_rect(ps, &placed_node_rects)
                    {
                        let af = board
                            .steps
                            .get(ps)
                            .and_then(|s| s.first())
                            .and_then(|&id| node_frame_id(id, anchors));
                        (ps, r, af)
                    } else {
                        let last_i = gi - 1;
                        (
                            groups[last_i].orig_step_idx.unwrap_or(last_i),
                            group_rects[last_i],
                            group_frame_id(&groups[last_i], anchors),
                        )
                    }
                } else {
                    // 未指定 from 与 dir：先查连线拓扑父步骤，让树状/分支图自然分叉
                    let group_set: HashSet<NodeId> = group.nodes.iter().copied().collect();
                    let edge_parent_step = board
                        .edges
                        .iter()
                        .filter(|e| {
                            group_set.contains(&e.to) && placed_node_rects.contains_key(&e.from)
                        })
                        .filter_map(|e| node_first_step.get(&e.from).copied())
                        .min();

                    if let Some(ep) = edge_parent_step
                        && let Some(r) = step_union_rect(ep, &placed_node_rects)
                    {
                        let af = board
                            .steps
                            .get(ep)
                            .and_then(|s| s.first())
                            .and_then(|&id| node_frame_id(id, anchors));
                        (ep, r, af)
                    } else if let Some(ps) = prev_orig
                        && let Some(r) = step_union_rect(ps, &placed_node_rects)
                    {
                        let af = board
                            .steps
                            .get(ps)
                            .and_then(|s| s.first())
                            .and_then(|&id| node_frame_id(id, anchors));
                        (ps, r, af)
                    } else {
                        let last_i = gi - 1;
                        (
                            groups[last_i].orig_step_idx.unwrap_or(last_i),
                            group_rects[last_i],
                            group_frame_id(&groups[last_i], anchors),
                        )
                    }
                };

            let existing_branches = *branch_counts.get(&anchor_step_key).unwrap_or(&0);

            // 2. 解析二维走位方向
            let dir = if let Some(d) = spec.dir {
                d
            } else if existing_branches >= 1 {
                // 同一锚点发出的第 2/3/... 条支线自动向不同方位扇形展开
                const FAN_DIRS: [StepDirection; 7] = [
                    StepDirection::BelowRight,
                    StepDirection::AboveRight,
                    StepDirection::Below,
                    StepDirection::Above,
                    StepDirection::BelowLeft,
                    StepDirection::AboveLeft,
                    StepDirection::Right,
                ];
                FAN_DIRS[(existing_branches - 1) % FAN_DIRS.len()]
            } else if gi == 1
                && group.nodes.len() == 1
                && node_is_sticky.get(&group.nodes[0]).copied().unwrap_or(false)
            {
                // 经典开场：封面正下方贴一张发问便签
                StepDirection::Below
            } else if is_chapter_start(board, group.orig_step_idx) {
                // 切换章节时主动转向二维新领地，打破单调直线
                if anchor_rect.center().x > 300.0 {
                    StepDirection::Below
                } else {
                    StepDirection::BelowRight
                }
            } else if right_streak >= 3 {
                // 连续横走 3 步后自然向下转弯，避免全景变细面条
                StepDirection::Below
            } else {
                StepDirection::Right
            };

            *branch_counts.entry(anchor_step_key).or_insert(0) += 1;
            if matches!(
                dir,
                StepDirection::Right | StepDirection::AboveRight | StepDirection::BelowRight
            ) {
                right_streak += 1;
            } else {
                right_streak = 0;
            }

            // 3. 计算初始候选矩形（跨分组框边界自动加宽呼吸间距）
            let crosses_frame =
                cur_frame != anchor_frame && (cur_frame.is_some() || anchor_frame.is_some());
            let gx = GAP_X + if crosses_frame { FRAME_EXTRA_GAP } else { 0.0 };
            let gy = GAP_Y + if crosses_frame { FRAME_EXTRA_GAP } else { 0.0 };
            let candidate = initial_candidate_rect(anchor_rect, dir, bw, bh, gx, gy);

            // 4. 沿 dir 单调推开所有冲突块，确保数学上 0 重叠
            resolve_story_collision(
                candidate,
                dir,
                cur_frame,
                &placed_boxes,
                CLEAR_X,
                CLEAR_Y,
                FRAME_PAD_X,
                FRAME_PAD_TOP,
                FRAME_PAD_BOTTOM,
            )
        };

        let cx = placed_rect.center().x;
        let cy = placed_rect.center().y;
        for &(nid, ox, oy) in &offsets {
            let nx = (cx + ox).round();
            let ny = (cy + oy).round();
            pos.insert(nid, (nx, ny));
            let nw = widths.get(&nid).copied().unwrap_or(400.0);
            let nh = heights.get(&nid).copied().unwrap_or(180.0);
            placed_node_rects.insert(nid, Rect::new(nx, ny, nw, nh));
        }

        group_rects.push(placed_rect);
        placed_boxes.push((placed_rect, cur_frame));
    }

    commit_positions(board, &pos);
}

fn is_chapter_start(board: &Board, orig_step_idx: Option<usize>) -> bool {
    let Some(s) = orig_step_idx else {
        return false;
    };
    s > 0 && board.chapters.iter().any(|c| c.start_step == s)
}

fn initial_candidate_rect(
    anchor: Rect,
    dir: StepDirection,
    bw: f32,
    bh: f32,
    gap_x: f32,
    gap_y: f32,
) -> Rect {
    let ac = anchor.center();
    let diag_dy = (anchor.h * 0.5 + bh * 0.5 + gap_y * 0.55) * 0.72;
    let (x, y) = match dir {
        StepDirection::Right => (anchor.right() + gap_x, ac.y - bh * 0.5),
        StepDirection::Left => (anchor.x - gap_x - bw, ac.y - bh * 0.5),
        StepDirection::Below => (ac.x - bw * 0.5, anchor.bottom() + gap_y),
        StepDirection::Above => (ac.x - bw * 0.5, anchor.y - gap_y - bh),
        StepDirection::BelowRight => (anchor.right() + gap_x * 0.90, ac.y + diag_dy - bh * 0.5),
        StepDirection::AboveRight => (anchor.right() + gap_x * 0.90, ac.y - diag_dy - bh * 0.5),
        StepDirection::BelowLeft => (
            anchor.x - gap_x * 0.90 - bw,
            ac.y + diag_dy - bh * 0.5,
        ),
        StepDirection::AboveLeft => (
            anchor.x - gap_x * 0.90 - bw,
            ac.y - diag_dy - bh * 0.5,
        ),
    };
    Rect::new(x, y, bw, bh)
}

#[allow(clippy::too_many_arguments)]
fn resolve_story_collision(
    mut cand: Rect,
    dir: StepDirection,
    cur_frame: Option<FreeId>,
    placed: &[(Rect, Option<FreeId>)],
    clear_x: f32,
    clear_y: f32,
    frame_pad_x: f32,
    frame_pad_top: f32,
    frame_pad_bottom: f32,
) -> Rect {
    let inflate = |r: Rect, has_frame: bool| -> Rect {
        if has_frame {
            Rect::new(
                r.x - frame_pad_x,
                r.y - frame_pad_top,
                r.w + frame_pad_x * 2.0,
                r.h + frame_pad_top + frame_pad_bottom,
            )
        } else {
            r
        }
    };

    for _ in 0..64 {
        let mut blocker_hit: Option<(Rect, f32, f32)> = None;
        for &(pr, pframe) in placed {
            let separate_frames =
                cur_frame != pframe && (cur_frame.is_some() || pframe.is_some());
            let a = inflate(cand, separate_frames && cur_frame.is_some());
            let b = inflate(pr, separate_frames && pframe.is_some());
            if rects_overlap_xy(a, b, clear_x, clear_y) {
                let extra_l = if separate_frames && cur_frame.is_some() {
                    frame_pad_x
                } else {
                    0.0
                };
                let extra_t = if separate_frames && cur_frame.is_some() {
                    frame_pad_top
                } else {
                    0.0
                };
                let extra_b = if separate_frames && cur_frame.is_some() {
                    frame_pad_bottom
                } else {
                    0.0
                };
                // 将冲突障碍物折算回 cand 坐标系，便于单步精确推出
                let eff_b = Rect::new(
                    b.x - extra_l,
                    b.y - extra_b,
                    b.w + extra_l * 2.0,
                    b.h + extra_t + extra_b,
                );
                blocker_hit = Some((eff_b, clear_x, clear_y));
                break;
            }
        }
        let Some((b, cx, cy)) = blocker_hit else {
            return cand;
        };

        // 严格单调推开：每个方向的推进都严格增大对应线性势函数，数学上杜绝震荡死循环
        match dir {
            StepDirection::Right => {
                cand.x = b.right() + cx;
            }
            StepDirection::Left => {
                cand.x = b.x - cx - cand.w;
            }
            StepDirection::Below => {
                cand.y = b.bottom() + cy;
            }
            StepDirection::Above => {
                cand.y = b.y - cy - cand.h;
            }
            StepDirection::BelowRight => {
                let dx = (b.right() + cx - cand.x).max(16.0);
                let dy = (b.bottom() + cy - cand.y).max(16.0);
                if dy <= dx {
                    cand.y += dy;
                } else {
                    cand.x += dx;
                }
            }
            StepDirection::AboveRight => {
                let dx = (b.right() + cx - cand.x).max(16.0);
                let dy = (cand.bottom() - (b.y - cy)).max(16.0);
                if dy <= dx {
                    cand.y -= dy;
                } else {
                    cand.x += dx;
                }
            }
            StepDirection::BelowLeft => {
                let dx = (cand.right() - (b.x - cx)).max(16.0);
                let dy = (b.bottom() + cy - cand.y).max(16.0);
                if dy <= dx {
                    cand.y += dy;
                } else {
                    cand.x -= dx;
                }
            }
            StepDirection::AboveLeft => {
                let dx = (cand.right() - (b.x - cx)).max(16.0);
                let dy = (cand.bottom() - (b.y - cy)).max(16.0);
                if dy <= dx {
                    cand.y -= dy;
                } else {
                    cand.x -= dx;
                }
            }
        }
    }

    // 极端兜底：直接落到全局包围盒之外的对应方向，确保 100% 不重叠
    if let Some(all) = Rect::union_all(placed.iter().map(|&(r, f)| inflate(r, f.is_some()))) {
        let pad_x = clear_x + frame_pad_x;
        let pad_y = clear_y + frame_pad_top;
        match dir {
            StepDirection::Right | StepDirection::BelowRight | StepDirection::AboveRight => {
                cand.x = all.right() + pad_x;
            }
            StepDirection::Left | StepDirection::BelowLeft | StepDirection::AboveLeft => {
                cand.x = all.x - pad_x - cand.w;
            }
            StepDirection::Below => {
                cand.y = all.bottom() + pad_y;
            }
            StepDirection::Above => {
                cand.y = all.y - pad_y - cand.h;
            }
        }
    }
    cand
}

fn rects_overlap_xy(a: Rect, b: Rect, margin_x: f32, margin_y: f32) -> bool {
    a.x - margin_x < b.right()
        && a.right() + margin_x > b.x
        && a.y - margin_y < b.bottom()
        && a.bottom() + margin_y > b.y
}

fn commit_positions(board: &mut Board, pos: &HashMap<NodeId, (f32, f32)>) {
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

/// 左大右叠（`hero_on_left = true`）或左叠右大（`hero_on_left = false`）局部排布，整体居中于 `(0, 0)`。
fn pack_hero_side(
    group: &[NodeId],
    widths: &HashMap<NodeId, f32>,
    heights: &HashMap<NodeId, f32>,
    hero_on_left: bool,
    gap_x: f32,
    side_gap_y: f32,
) -> (Vec<(NodeId, f32, f32)>, f32, f32) {
    if group.len() <= 1 {
        return pack_local_cluster(group, widths, heights, true, gap_x);
    }
    let hero_id = group[0];
    let hero_w = widths.get(&hero_id).copied().unwrap_or(440.0);
    let hero_h = heights.get(&hero_id).copied().unwrap_or(200.0);

    let (side_offsets, side_w, side_h) =
        pack_local_cluster(&group[1..], widths, heights, false, side_gap_y);

    let total_w = hero_w + gap_x + side_w;
    let total_h = hero_h.max(side_h);
    let mut out = Vec::with_capacity(group.len());

    if hero_on_left {
        let hero_x = -total_w * 0.5;
        let side_cx = -total_w * 0.5 + hero_w + gap_x + side_w * 0.5;
        out.push((hero_id, hero_x, -hero_h * 0.5));
        for (nid, ox, oy) in side_offsets {
            out.push((nid, side_cx + ox, oy));
        }
    } else {
        let side_cx = -total_w * 0.5 + side_w * 0.5;
        let hero_x = -total_w * 0.5 + side_w + gap_x;
        for (nid, ox, oy) in side_offsets {
            out.push((nid, side_cx + ox, oy));
        }
        out.push((hero_id, hero_x, -hero_h * 0.5));
    }
    (out, total_w, total_h)
}

/// 上方横跨主卡 + 下方剩余卡水平并排的局部排布，整体居中于 `(0, 0)`。
fn pack_hero_top(
    group: &[NodeId],
    widths: &HashMap<NodeId, f32>,
    heights: &HashMap<NodeId, f32>,
    row_gap_x: f32,
    gap_y: f32,
) -> (Vec<(NodeId, f32, f32)>, f32, f32) {
    if group.len() <= 1 {
        return pack_local_cluster(group, widths, heights, true, row_gap_x);
    }
    let hero_id = group[0];
    let hero_w = widths.get(&hero_id).copied().unwrap_or(440.0);
    let hero_h = heights.get(&hero_id).copied().unwrap_or(200.0);

    let (row_offsets, row_w, row_h) =
        pack_local_cluster(&group[1..], widths, heights, true, row_gap_x);

    let total_w = hero_w.max(row_w);
    let total_h = hero_h + gap_y + row_h;
    let hero_y = -total_h * 0.5;
    let row_cy = -total_h * 0.5 + hero_h + gap_y + row_h * 0.5;

    let mut out = Vec::with_capacity(group.len());
    out.push((hero_id, -hero_w * 0.5, hero_y));
    for (nid, ox, oy) in row_offsets {
        out.push((nid, ox, row_cy + oy));
    }
    (out, total_w, total_h)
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

/// Choose the local cluster shape (row / column / hero-left / hero-top / 2-col grid)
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
    if group.len() >= 3 {
        let hero_left = pack_hero_side(group, widths, heights, true, gap, 28.0);
        if score(hero_left.1, hero_left.2) > score(best.1, best.2) {
            best = hero_left;
        }
        let hero_top = pack_hero_top(group, widths, heights, gap, 32.0);
        if score(hero_top.1, hero_top.2) > score(best.1, best.2) {
            best = hero_top;
        }
    }
    if group.len() >= 4 {
        let grid = pack_two_column_grid(group, widths, heights, gap, 30.0);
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
    rects_overlap_xy(a, b, margin, margin)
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

    #[test]
    fn step_arrange_recipes_and_wide_image_default_widths_behave_cleanly() {
        let wide_img = NodeContent::Image {
            asset: None,
            crop: None,
            frame: crate::model::ImageFrame::Window,
            markdown: String::new(),
        };
        assert_eq!(default_node_width_with_image(&wide_img, Some((1920, 1080))), 600.0);
        assert_eq!(default_node_width_with_image(&wide_img, Some((1200, 900))), 540.0);
        assert_eq!(default_node_width_with_image(&wide_img, Some((800, 800))), 460.0);
        assert_eq!(default_node_width_with_image(&wide_img, Some((390, 844))), 380.0);

        // Verify HeroLeft, HeroRight, HeroTop, and FlowVertical 4-card Grid packing
        let mut board = Board::empty(TemplateId::Beige);
        let h1 = make_text_node(1, "# 主图/主卡", TextSize::L);
        let s1 = make_text_node(2, "# 副卡 A\n- 一\n- 二", TextSize::S);
        let s2 = make_text_node(3, "# 副卡 B\n- 一", TextSize::S);
        let h2 = make_text_node(4, "# 镜像主卡", TextSize::L);
        let m1 = make_text_node(5, "# 左副卡 A", TextSize::S);
        let m2 = make_text_node(6, "# 左副卡 B", TextSize::S);
        let top = make_text_node(7, "# 上横跨主卡", TextSize::L);
        let b1 = make_text_node(8, "# 下左", TextSize::S);
        let b2 = make_text_node(9, "# 下右", TextSize::S);
        let g1 = make_text_node(10, "# 格1", TextSize::S);
        let g2 = make_text_node(11, "# 格2", TextSize::S);
        let g3 = make_text_node(12, "# 格3", TextSize::S);
        let g4 = make_text_node(13, "# 格4", TextSize::S);

        board.nodes = vec![
            h1.clone(), s1.clone(), s2.clone(),
            h2.clone(), m1.clone(), m2.clone(),
            top.clone(), b1.clone(), b2.clone(),
            g1.clone(), g2.clone(), g3.clone(), g4.clone(),
        ];
        board.steps = vec![
            vec![h1.id, s1.id, s2.id],
            vec![h2.id, m1.id, m2.id],
            vec![top.id, b1.id, b2.id],
            vec![g1.id, g2.id, g3.id, g4.id],
        ];

        let anchors = LayoutAnchors {
            step_specs: vec![
                StepLayoutSpec { arrange: StepArrange::HeroLeft, ..Default::default() },
                StepLayoutSpec { arrange: StepArrange::HeroRight, ..Default::default() },
                StepLayoutSpec { arrange: StepArrange::HeroTop, ..Default::default() },
                StepLayoutSpec { arrange: StepArrange::Auto, ..Default::default() },
            ],
            ..Default::default()
        };

        let rects = apply_layout(&mut board, LayoutMode::FlowVertical, &anchors, |n| {
            estimate_node_height(n, None)
        });
        assert_no_overlap(&rects);

        // HeroLeft: h1 left of s1/s2, s1 above s2
        assert!(rects[&h1.id].right() < rects[&s1.id].x);
        assert!(rects[&s1.id].bottom() < rects[&s2.id].y);
        // HeroRight: m1/m2 left of h2, m1 above m2
        assert!(rects[&m1.id].right() < rects[&h2.id].x);
        assert!(rects[&m1.id].bottom() < rects[&m2.id].y);
        // HeroTop: top above b1 & b2, b1 left of b2
        assert!(rects[&top.id].bottom() < rects[&b1.id].y);
        assert!(rects[&top.id].bottom() < rects[&b2.id].y);
        assert!(rects[&b1.id].right() < rects[&b2.id].x);
        // FlowVertical Auto on 4 cards wraps into 2-col grid: g1 left of g2, g1 above g3
        assert!(rects[&g1.id].right() < rects[&g2.id].x);
        assert!(rects[&g1.id].bottom() < rects[&g3.id].y);
    }

    #[test]
    fn chapter_map_creates_2d_serpentine_chapter_territories_without_overlap() {
        let mut board = Board::empty(TemplateId::Beige);
        for i in 0..9u128 {
            let n = make_text_node(i + 1, &format!("# 步骤 {}\n内容摘要", i + 1), TextSize::M);
            let nid = n.id;
            board.nodes.push(n);
            board.steps.push(vec![nid]);
        }
        board.chapters = vec![
            crate::model::Chapter {
                id: crate::model::ChapterId::from_u128(1),
                title: "入门".into(),
                start_step: 0,
            },
            crate::model::Chapter {
                id: crate::model::ChapterId::from_u128(2),
                title: "进阶".into(),
                start_step: 3,
            },
            crate::model::Chapter {
                id: crate::model::ChapterId::from_u128(3),
                title: "实战".into(),
                start_step: 6,
            },
        ];

        let rects = apply_layout(
            &mut board,
            LayoutMode::ChapterMap,
            &LayoutAnchors::default(),
            |n| estimate_node_height(n, None),
        );
        assert_no_overlap(&rects);

        // Band 0 (steps 0..3) moves L->R; Band 1 (steps 3..6) lies below Band 0 and sweeps R->L
        assert!(rects[&board.nodes[0].id].x < rects[&board.nodes[2].id].x);
        assert!(rects[&board.nodes[2].id].bottom() < rects[&board.nodes[3].id].y);
        assert!(rects[&board.nodes[3].id].x > rects[&board.nodes[5].id].x);
        // Band 2 (steps 6..9) lies below Band 1 and sweeps L->R again
        assert!(rects[&board.nodes[5].id].bottom() < rects[&board.nodes[6].id].y);
        assert!(rects[&board.nodes[6].id].x < rects[&board.nodes[8].id].x);

        // Overview aspect ratio should be compact 2D rather than an extreme 1D strip
        let bounds = Rect::union_all(rects.values().copied()).unwrap();
        let aspect = bounds.w / bounds.h.max(1.0);
        assert!(
            aspect > 0.6 && aspect < 3.0,
            "chapter_map should form a balanced 2D map, got w={}, h={}, aspect={aspect}",
            bounds.w,
            bounds.h
        );
    }

    #[test]
    fn story_map_supports_relative_branches_revisit_anchors_and_collision_avoidance() {
        let mut board = Board::empty(TemplateId::Beige);
        let cover = make_text_node(1, "# 封面总览", TextSize::L);
        let hook = make_text_node(2, "# 提问便签", TextSize::S);
        let branch_a = make_text_node(3, "# 模块 A", TextSize::M);
        let detail_a = make_text_node(4, "# 案例 A", TextSize::M);
        let branch_b = make_text_node(5, "# 模块 B", TextSize::M);
        let collide_test = make_text_node(6, "# 同向追加卡", TextSize::M);

        board.nodes = vec![
            cover.clone(),
            hook.clone(),
            branch_a.clone(),
            detail_a.clone(),
            branch_b.clone(),
            collide_test.clone(),
        ];
        // Step 4 revisits cover; Step 5 branches below_right from the revisited cover!
        board.steps = vec![
            vec![cover.id],
            vec![hook.id],
            vec![branch_a.id],
            vec![detail_a.id],
            vec![cover.id],
            vec![branch_b.id],
            vec![collide_test.id],
        ];

        let anchors = LayoutAnchors {
            step_specs: vec![
                StepLayoutSpec::default(),
                StepLayoutSpec { dir: Some(StepDirection::Below), ..Default::default() },
                StepLayoutSpec { from_step: Some(0), dir: Some(StepDirection::AboveRight), ..Default::default() },
                StepLayoutSpec { dir: Some(StepDirection::Right), ..Default::default() },
                StepLayoutSpec::default(), // revisit step
                StepLayoutSpec { dir: Some(StepDirection::BelowRight), ..Default::default() },
                // Deliberately request AboveRight from step 0 again to exercise collision push-out!
                StepLayoutSpec { from_step: Some(0), dir: Some(StepDirection::AboveRight), ..Default::default() },
            ],
            ..Default::default()
        };

        let rects = apply_layout(&mut board, LayoutMode::StoryMap, &anchors, |n| {
            estimate_node_height(n, None)
        });
        assert_no_overlap(&rects);

        // hook is directly below cover
        assert!(rects[&hook.id].y > rects[&cover.id].bottom());
        // branch_a is above-right of cover; detail_a continues right of branch_a
        assert!(rects[&branch_a.id].x > rects[&cover.id].right());
        assert!(rects[&branch_a.id].center().y < rects[&cover.id].center().y);
        assert!(rects[&detail_a.id].x > rects[&branch_a.id].right());
        // branch_b anchored off revisit step 4 (= cover) went below-right of cover
        assert!(rects[&branch_b.id].x > rects[&cover.id].right());
        assert!(rects[&branch_b.id].center().y > rects[&cover.id].center().y);
    }

    #[test]
    fn story_map_auto_branches_on_edges_and_turns_without_explicit_specs() {
        let mut board = Board::empty(TemplateId::Beige);
        let root = make_text_node(1, "# 平台总览", TextSize::L);
        let mod_a = make_text_node(2, "# 访谈录制", TextSize::M);
        let mod_b = make_text_node(3, "# 自动编码", TextSize::M);
        let mod_c = make_text_node(4, "# 洞察报告", TextSize::M);
        let sub_a = make_text_node(5, "# 实操要点", TextSize::M);

        board.nodes = vec![
            root.clone(),
            mod_a.clone(),
            mod_b.clone(),
            mod_c.clone(),
            sub_a.clone(),
        ];
        board.edges = vec![
            crate::model::Edge {
                id: crate::model::EdgeId::from_u128(1),
                from: root.id,
                to: mod_a.id,
                label: String::new(),
                from_side: crate::model::Side::Auto,
                to_side: crate::model::Side::Auto,
            },
            crate::model::Edge {
                id: crate::model::EdgeId::from_u128(2),
                from: root.id,
                to: mod_b.id,
                label: String::new(),
                from_side: crate::model::Side::Auto,
                to_side: crate::model::Side::Auto,
            },
            crate::model::Edge {
                id: crate::model::EdgeId::from_u128(3),
                from: root.id,
                to: mod_c.id,
                label: String::new(),
                from_side: crate::model::Side::Auto,
                to_side: crate::model::Side::Auto,
            },
            crate::model::Edge {
                id: crate::model::EdgeId::from_u128(4),
                from: mod_a.id,
                to: sub_a.id,
                label: String::new(),
                from_side: crate::model::Side::Auto,
                to_side: crate::model::Side::Auto,
            },
        ];
        board.steps = vec![
            vec![root.id],
            vec![mod_a.id],
            vec![mod_b.id],
            vec![mod_c.id],
            vec![sub_a.id],
        ];

        let rects = apply_layout(
            &mut board,
            LayoutMode::StoryMap,
            &LayoutAnchors::default(),
            |n| estimate_node_height(n, None),
        );
        assert_no_overlap(&rects);

        // Fan-out from root should spread in 2D (not all on y = 0!)
        let min_y = rects.values().map(|r| r.center().y).fold(f32::INFINITY, f32::min);
        let max_y = rects.values().map(|r| r.center().y).fold(f32::NEG_INFINITY, f32::max);
        assert!(max_y - min_y > 200.0, "expected 2D vertical spread, got {min_y}..{max_y}");
    }
}
