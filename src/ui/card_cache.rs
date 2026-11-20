//! Unified world-space (`s = 1.0`) Retina texture cache for all canvas cards and labels.
//!
//! Every card is laid out and baked once from a single declarative plan (`CardPlan`) into a
//! GPU-ready [`BakedSurface`]. At rest, during panning, during Overview (`F`), and when landing
//! on a focused step with an orange ring, GPUI paints the **exact same GPU texture** — eliminating
//! dual-renderer popping, CoreText glyph-atlas thrashing, and Taffy flexbox subpixel jitter.
//!
//! Resolution automatically upgrades from `2.0x` to `4.0x` for visible cards when zoomed past
//! `145%`, using the exact same layout plan for 0.000px visual shift.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use gpui::{FontWeight, Hsla, Rgba, Window};

use crate::engine::{CodeSpan, InlineStyle, Rect, parse_inline_markup};
use crate::model::{Board, Node, NodeContent, NodeId, StyleId};
use crate::platform::{
    BakedSurface, DrawOp, RasterizedText, TextRasterSpec, TextSpanStyle, measure_text_block,
    rasterize_surface, rasterize_text_block,
};
use crate::theme::Template;

/// Standard Retina baking scale (sharp up to ~150% camera zoom on 2x Retina displays).
pub const STANDARD_RASTER_SCALE: f32 = 2.0;
/// High-zoom Retina baking scale lazily used only for visible cards above `HIGH_ZOOM_THRESHOLD`.
pub const HIGH_ZOOM_RASTER_SCALE: f32 = 4.0;
/// Camera zoom above which visible cards lazily upgrade to [`HIGH_ZOOM_RASTER_SCALE`].
pub const HIGH_ZOOM_THRESHOLD: f32 = 1.45;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RasterTier {
    Standard,
    HighZoom,
}

impl RasterTier {
    pub fn for_zoom(cam_s: f32) -> Self {
        if cam_s > HIGH_ZOOM_THRESHOLD {
            Self::HighZoom
        } else {
            Self::Standard
        }
    }

    pub const fn scale(self) -> f32 {
        match self {
            Self::Standard => STANDARD_RASTER_SCALE,
            Self::HighZoom => HIGH_ZOOM_RASTER_SCALE,
        }
    }
}

/// One baked dynamic list item or code line, positioned in world coordinates relative to its card.
#[derive(Clone)]
pub struct BakedItem {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub surface: BakedSurface,
}

/// Baked card textures at one [`RasterTier`].
#[derive(Clone)]
pub struct BakedCard {
    pub world_w: f32,
    pub world_h: f32,
    pub rotation: f32,
    pub corner_radius: f32,
    /// Single unified texture of the complete card (used whenever all items are settled).
    pub full: BakedSurface,
    /// Lazily baked card chrome without dynamic items (used only during line-by-line reveal).
    pub base: Option<BakedSurface>,
    /// Lazily baked per-item textures matching `full` pixel-for-pixel.
    pub items: Vec<BakedItem>,
}

struct ItemPlan {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    ops: Vec<DrawOp>,
}

struct CardPlan {
    world_w: f32,
    world_h: f32,
    /// Natural height required by the card's content before applying `node.min_h`.
    content_h: f32,
    rotation: f32,
    corner_radius: f32,
    base_ops: Vec<DrawOp>,
    full_ops: Vec<DrawOp>,
    items: Vec<ItemPlan>,
}

/// Session-wide cache of unified card plans, GPU card surfaces, and standalone label textures.
#[derive(Default)]
pub struct CardTextureCache {
    plan_hashes: HashMap<NodeId, u64>,
    plans: HashMap<NodeId, CardPlan>,
    cards: HashMap<(NodeId, RasterTier), BakedCard>,
    labels: HashMap<u64, RasterizedText>,
}

impl CardTextureCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Natural minimum height required by `id`'s content (ignoring `node.min_h`).
    pub fn node_content_height(&self, id: NodeId) -> Option<f32> {
        self.plans.get(&id).map(|plan| plan.content_h)
    }

    /// Release all cached GPU textures from GPUI's `MetalAtlas`.
    pub fn clear(&mut self, window: &mut Window) {
        self.plan_hashes.clear();
        self.plans.clear();
        for (_, card) in self.cards.drain() {
            drop_baked_card(card, window);
        }
        for (_, label) in self.labels.drain() {
            let _ = window.drop_image(label.image);
        }
    }

    /// Synchronize cached card plans against `board`, invalidating **only** nodes whose visual
    /// content/style/size changed (moving `node.x / node.y` re-bakes zero GPU textures!).
    pub fn sync_board(
        &mut self,
        board: &Board,
        template: &Template,
        highlight_cache: &HashMap<NodeId, Vec<Vec<CodeSpan>>>,
        window: &mut Window,
    ) -> HashMap<NodeId, Rect> {
        // 1. Evict deleted nodes from plans & GPU atlas.
        let live_ids: std::collections::HashSet<NodeId> =
            board.nodes.iter().map(|n| n.id).collect();
        let dead_ids: Vec<NodeId> = self
            .plans
            .keys()
            .copied()
            .filter(|id| !live_ids.contains(id))
            .collect();
        for dead in dead_ids {
            self.plan_hashes.remove(&dead);
            self.plans.remove(&dead);
            for tier in [RasterTier::Standard, RasterTier::HighZoom] {
                if let Some(card) = self.cards.remove(&(dead, tier)) {
                    drop_baked_card(card, window);
                }
            }
        }

        // 2. Recompute plans only for new or content-modified nodes.
        let mut rects = HashMap::with_capacity(board.nodes.len());
        for node in &board.nodes {
            let content_hash = hash_node_visual_content(node, template);
            let needs_rebuild = self.plan_hashes.get(&node.id) != Some(&content_hash);
            if needs_rebuild {
                self.plans.remove(&node.id);
                for tier in [RasterTier::Standard, RasterTier::HighZoom] {
                    if let Some(card) = self.cards.remove(&(node.id, tier)) {
                        drop_baked_card(card, window);
                    }
                }
                self.plan_hashes.insert(node.id, content_hash);
            }
            let plan = self.ensure_plan(node, template, highlight_cache);
            rects.insert(node.id, Rect::new(node.x, node.y, plan.world_w, plan.world_h));
        }
        rects
    }

    /// Ensure every node in `board` has an exact synchronous world-space layout plan (used at init).
    pub fn node_rects(
        &mut self,
        board: &Board,
        template: &Template,
        highlight_cache: &HashMap<NodeId, Vec<Vec<CodeSpan>>>,
    ) -> HashMap<NodeId, Rect> {
        let mut rects = HashMap::with_capacity(board.nodes.len());
        for node in &board.nodes {
            let content_hash = hash_node_visual_content(node, template);
            self.plan_hashes.insert(node.id, content_hash);
            let plan = self.ensure_plan(node, template, highlight_cache);
            rects.insert(node.id, Rect::new(node.x, node.y, plan.world_w, plan.world_h));
        }
        rects
    }

    /// Look up or lazily bake a card's GPU surface at the requested [`RasterTier`].
    ///
    /// When `need_item_layers` is `true` (only during active line-by-line reveal on this card),
    /// also lazily bakes `base` + per-item surfaces from the exact same `CardPlan`.
    pub fn get_or_bake_card(
        &mut self,
        node: &Node,
        tier: RasterTier,
        need_item_layers: bool,
        template: &Template,
        highlight_cache: &HashMap<NodeId, Vec<Vec<CodeSpan>>>,
    ) -> Option<&BakedCard> {
        self.ensure_plan(node, template, highlight_cache);
        let key = (node.id, tier);

        if !self.cards.contains_key(&key) {
            let plan = self.plans.get(&node.id)?;
            let full = rasterize_surface(
                plan.world_w,
                plan.world_h,
                plan.rotation,
                tier.scale(),
                &plan.full_ops,
            )?;
            self.cards.insert(
                key,
                BakedCard {
                    world_w: plan.world_w,
                    world_h: plan.world_h,
                    rotation: plan.rotation,
                    corner_radius: plan.corner_radius,
                    full,
                    base: None,
                    items: Vec::new(),
                },
            );
        }

        if need_item_layers {
            let needs_bake = self
                .cards
                .get(&key)
                .is_some_and(|c| c.base.is_none());
            if needs_bake {
                let plan = self.plans.get(&node.id)?;
                if !plan.items.is_empty() {
                    let scale = tier.scale();
                    let base = rasterize_surface(
                        plan.world_w,
                        plan.world_h,
                        plan.rotation,
                        scale,
                        &plan.base_ops,
                    )?;
                    let mut baked_items = Vec::with_capacity(plan.items.len());
                    for item in &plan.items {
                        if let Some(surface) =
                            rasterize_surface(item.w, item.h, 0.0, scale, &item.ops)
                        {
                            baked_items.push(BakedItem {
                                x: item.x,
                                y: item.y,
                                w: item.w,
                                h: item.h,
                                surface,
                            });
                        }
                    }
                    if let Some(card) = self.cards.get_mut(&key) {
                        card.base = Some(base);
                        card.items = baked_items;
                    }
                }
            }
        }

        self.cards.get(&key)
    }

    /// Look up or lazily bake a standalone single-line label (frame title, free label, edge pill).
    #[allow(clippy::too_many_arguments)]
    pub fn get_or_bake_label(
        &mut self,
        text: &str,
        mono: bool,
        world_font_size: f32,
        weight: FontWeight,
        line_height_ratio: f32,
        color: Hsla,
        tier: RasterTier,
    ) -> Option<&RasterizedText> {
        let rgba = hsla_to_rgba(color);
        let scale = tier.scale();
        let line_height = world_font_size * line_height_ratio;
        let key = hash_label(text, mono, world_font_size, weight.0, line_height, rgba, scale);
        if !self.labels.contains_key(&key) {
            let baked = rasterize_text_block(&TextRasterSpec {
                text,
                mono,
                font_size: world_font_size,
                font_weight: weight.0,
                line_height,
                color: rgba,
                max_width: None,
                spans: &[],
                scale,
            })?;
            self.labels.insert(key, baked);
        }
        self.labels.get(&key)
    }

    fn ensure_plan(
        &mut self,
        node: &Node,
        template: &Template,
        highlight_cache: &HashMap<NodeId, Vec<Vec<CodeSpan>>>,
    ) -> &CardPlan {
        self.plans.entry(node.id).or_insert_with(|| {
            let code_lines = highlight_cache.get(&node.id).map(Vec::as_slice);
            build_card_plan(node, template, code_lines)
        })
    }
}

/// Convert a GPUI [`Hsla`] color to `[r, g, b, a]` in `0.0..=1.0`.
pub fn hsla_to_rgba(color: Hsla) -> [f32; 4] {
    let rgba: Rgba = color.into();
    [rgba.r, rgba.g, rgba.b, rgba.a]
}

fn build_card_plan(
    node: &Node,
    template: &Template,
    code_lines: Option<&[Vec<CodeSpan>]>,
) -> CardPlan {
    match &node.content {
        NodeContent::Text {
            size,
            tag,
            title,
            body,
            items,
            ..
        } => plan_text_card(node, *size, tag, title, body, items, template),
        NodeContent::Sticky { tag, title } => plan_sticky_card(node, tag, title, template),
        NodeContent::Image { caption, sub, .. } => plan_image_card(node, caption, sub, template),
        NodeContent::Code {
            lang,
            code,
            title,
            file,
            line_numbers,
            ..
        } => plan_code_card(node, *lang, code, title, file, *line_numbers, code_lines, template),
    }
}

fn plan_text_card(
    node: &Node,
    size: crate::model::TextSize,
    tag: &str,
    title: &str,
    body: &str,
    items: &[String],
    template: &Template,
) -> CardPlan {
    let style = template.card_style(&node.style);
    let m = &template.text_metrics;
    let preset = m.preset(size);
    let is_dark = style.id.as_str() == StyleId::DARK_ID;
    let pad = preset.padding;
    let inner_w = (node.w - pad * 2.0).max(20.0);

    let mut base_ops = Vec::new();
    let mut item_plans = Vec::new();
    let mut y = pad;
    let mut has_prev_block = false;

    if !tag.is_empty() {
        let lh = m.tag_size * 1.35;
        let color = hsla_to_rgba(style.tag);
        let (_, h) = measure_text_block(&TextRasterSpec {
            text: tag,
            mono: false,
            font_size: m.tag_size,
            font_weight: FontWeight::MEDIUM.0,
            line_height: lh,
            color,
            max_width: Some(inner_w),
            spans: &[],
            scale: STANDARD_RASTER_SCALE,
        });
        base_ops.push(DrawOp::Text {
            x: pad,
            y,
            max_width: Some(inner_w),
            clip_width: None,
            align_right_to: None,
            text: tag.to_string(),
            mono: false,
            font_size: m.tag_size,
            font_weight: FontWeight::MEDIUM.0,
            line_height: lh,
            color,
            spans: Vec::new(),
        });
        y += h;
        has_prev_block = true;
    }

    if !title.is_empty() {
        if has_prev_block {
            y += m.block_gap;
        }
        let lh = preset.title_size * m.title_line_height;
        let color = hsla_to_rgba(style.text);
        let (_, h) = measure_text_block(&TextRasterSpec {
            text: title,
            mono: false,
            font_size: preset.title_size,
            font_weight: FontWeight::SEMIBOLD.0,
            line_height: lh,
            color,
            max_width: Some(inner_w),
            spans: &[],
            scale: STANDARD_RASTER_SCALE,
        });
        base_ops.push(DrawOp::Text {
            x: pad,
            y,
            max_width: Some(inner_w),
            clip_width: None,
            align_right_to: None,
            text: title.to_string(),
            mono: false,
            font_size: preset.title_size,
            font_weight: FontWeight::SEMIBOLD.0,
            line_height: lh,
            color,
            spans: Vec::new(),
        });
        y += h;
        has_prev_block = true;
    }

    if !body.is_empty() {
        if has_prev_block {
            y += m.block_gap;
        }
        let lh = preset.body_size * m.body_line_height;
        let color = hsla_to_rgba(style.body);
        let (plain, spans) = build_inline_spans(body, is_dark, template);
        let (_, h) = measure_text_block(&TextRasterSpec {
            text: &plain,
            mono: false,
            font_size: preset.body_size,
            font_weight: FontWeight::NORMAL.0,
            line_height: lh,
            color,
            max_width: Some(inner_w),
            spans: &spans,
            scale: STANDARD_RASTER_SCALE,
        });
        base_ops.push(DrawOp::Text {
            x: pad,
            y,
            max_width: Some(inner_w),
            clip_width: None,
            align_right_to: None,
            text: plain,
            mono: false,
            font_size: preset.body_size,
            font_weight: FontWeight::NORMAL.0,
            line_height: lh,
            color,
            spans,
        });
        y += h;
        has_prev_block = true;
    }

    if !items.is_empty() {
        if has_prev_block {
            y += m.block_gap;
        }
        let item_x_off = m.list_number_width + m.list_number_gap;
        let item_w = (inner_w - item_x_off).max(20.0);
        let body_lh = preset.body_size * m.list_line_height;
        let body_color = hsla_to_rgba(style.body);
        let num_color = hsla_to_rgba(if is_dark {
            template.highlight
        } else {
            template.list_number
        });
        // Both numeral and body center inside `body_lh`; tiny optical nudge aligns their baselines.
        let num_y_off = 0.5_f32;

        for (idx, item) in items.iter().enumerate() {
            if idx > 0 {
                y += m.list_item_gap;
            }
            let (plain, spans) = build_inline_spans(item, is_dark, template);
            let (_, th) = measure_text_block(&TextRasterSpec {
                text: &plain,
                mono: false,
                font_size: preset.body_size,
                font_weight: FontWeight::NORMAL.0,
                line_height: body_lh,
                color: body_color,
                max_width: Some(item_w),
                spans: &spans,
                scale: STANDARD_RASTER_SCALE,
            });
            let row_h = th.max(body_lh);
            let ops = vec![
                DrawOp::Text {
                    x: 0.0,
                    y: num_y_off,
                    max_width: None,
                    clip_width: Some(m.list_number_width),
                    align_right_to: None,
                    text: format!("{}", idx + 1),
                    mono: false,
                    font_size: m.list_number_size,
                    font_weight: FontWeight::SEMIBOLD.0,
                    line_height: body_lh,
                    color: num_color,
                    spans: Vec::new(),
                },
                DrawOp::Text {
                    x: item_x_off,
                    y: 0.0,
                    max_width: Some(item_w),
                    clip_width: None,
                    align_right_to: None,
                    text: plain,
                    mono: false,
                    font_size: preset.body_size,
                    font_weight: FontWeight::NORMAL.0,
                    line_height: body_lh,
                    color: body_color,
                    spans,
                },
            ];
            item_plans.push(ItemPlan {
                x: pad,
                y,
                w: inner_w,
                h: row_h,
                ops,
            });
            y += row_h;
        }
    }

    let content_h = (y + pad).ceil();
    let world_h = content_h.max(node.min_h).ceil();
    let bg_op = DrawOp::RoundedRect {
        x: 0.0,
        y: 0.0,
        w: node.w,
        h: world_h,
        radius: style.radius,
        fill: Some(hsla_to_rgba(style.bg)),
        stroke: style.border.map(|b| (hsla_to_rgba(b), 1.0)),
    };

    let mut full_base = Vec::with_capacity(base_ops.len() + 1);
    full_base.push(bg_op);
    full_base.extend(base_ops);

    let full_ops = compose_full_ops(&full_base, &item_plans);
    CardPlan {
        world_w: node.w,
        world_h,
        content_h,
        rotation: node.rotation,
        corner_radius: style.radius,
        base_ops: full_base,
        full_ops,
        items: item_plans,
    }
}

fn plan_sticky_card(node: &Node, tag: &str, title: &str, template: &Template) -> CardPlan {
    let style = template.card_style(&node.style);
    let m = &template.sticky_metrics;
    let pad = m.padding;
    let inner_w = (node.w - pad * 2.0).max(20.0);

    let mut content_ops = Vec::new();
    let mut y = pad;
    let mut has_prev = false;

    if !tag.is_empty() {
        let tag_sz = template.text_metrics.tag_size;
        let lh = tag_sz * 1.35;
        let color = hsla_to_rgba(style.tag);
        let (_, h) = measure_text_block(&TextRasterSpec {
            text: tag,
            mono: false,
            font_size: tag_sz,
            font_weight: FontWeight::MEDIUM.0,
            line_height: lh,
            color,
            max_width: Some(inner_w),
            spans: &[],
            scale: STANDARD_RASTER_SCALE,
        });
        content_ops.push(DrawOp::Text {
            x: pad,
            y,
            max_width: Some(inner_w),
            clip_width: None,
            align_right_to: None,
            text: tag.to_string(),
            mono: false,
            font_size: tag_sz,
            font_weight: FontWeight::MEDIUM.0,
            line_height: lh,
            color,
            spans: Vec::new(),
        });
        y += h;
        has_prev = true;
    }

    if !title.is_empty() {
        if has_prev {
            y += m.block_gap;
        }
        let lh = m.title_size * m.title_line_height;
        let color = hsla_to_rgba(style.text);
        let (_, h) = measure_text_block(&TextRasterSpec {
            text: title,
            mono: false,
            font_size: m.title_size,
            font_weight: FontWeight::MEDIUM.0,
            line_height: lh,
            color,
            max_width: Some(inner_w),
            spans: &[],
            scale: STANDARD_RASTER_SCALE,
        });
        content_ops.push(DrawOp::Text {
            x: pad,
            y,
            max_width: Some(inner_w),
            clip_width: None,
            align_right_to: None,
            text: title.to_string(),
            mono: false,
            font_size: m.title_size,
            font_weight: FontWeight::MEDIUM.0,
            line_height: lh,
            color,
            spans: Vec::new(),
        });
        y += h;
    }

    let content_h = (y + pad).ceil();
    let world_h = content_h.max(node.min_h).ceil();
    let mut ops = Vec::with_capacity(content_ops.len() + 1);
    ops.push(DrawOp::RoundedRect {
        x: 0.0,
        y: 0.0,
        w: node.w,
        h: world_h,
        radius: style.radius,
        fill: Some(hsla_to_rgba(style.bg)),
        stroke: style.border.map(|b| (hsla_to_rgba(b), 1.0)),
    });
    ops.extend(content_ops);

    CardPlan {
        world_w: node.w,
        world_h,
        content_h,
        rotation: node.rotation,
        corner_radius: style.radius,
        base_ops: ops.clone(),
        full_ops: ops,
        items: Vec::new(),
    }
}

fn plan_image_card(node: &Node, caption: &str, sub: &str, template: &Template) -> CardPlan {
    let style = template.card_style(&node.style);
    let m = &template.image_metrics;
    let pad = m.padding;
    let inner_w = (node.w - pad * 2.0).max(20.0);

    // Measure caption/subtitle block first so stretching `min_h` expands the image box cleanly.
    let meta_x = pad + 6.0;
    let meta_w = (inner_w - 12.0).max(20.0);
    let mut meta_h = 0.0_f32;
    let mut caption_h = 0.0_f32;
    let mut sub_h = 0.0_f32;

    if !caption.is_empty() || !sub.is_empty() {
        meta_h += m.block_gap;
        if !caption.is_empty() {
            let lh = m.caption_size * 1.35;
            let (_, h) = measure_text_block(&TextRasterSpec {
                text: caption,
                mono: false,
                font_size: m.caption_size,
                font_weight: FontWeight::MEDIUM.0,
                line_height: lh,
                color: hsla_to_rgba(style.text),
                max_width: Some(meta_w),
                spans: &[],
                scale: STANDARD_RASTER_SCALE,
            });
            caption_h = h;
            meta_h += h;
            if !sub.is_empty() {
                meta_h += 4.0;
            }
        }
        if !sub.is_empty() {
            let lh = m.sub_size * 1.35;
            let (_, h) = measure_text_block(&TextRasterSpec {
                text: sub,
                mono: false,
                font_size: m.sub_size,
                font_weight: FontWeight::NORMAL.0,
                line_height: lh,
                color: hsla_to_rgba(style.tag),
                max_width: Some(meta_w),
                spans: &[],
                scale: STANDARD_RASTER_SCALE,
            });
            sub_h = h;
            meta_h += h;
        }
        meta_h += 4.0;
    }

    let content_h = (pad + m.image_height + meta_h + pad).ceil();
    let world_h = content_h.max(node.min_h).ceil();
    let img_h = (world_h - pad * 2.0 - meta_h).max(m.image_height);

    let mut content_ops = Vec::new();
    let mut y = pad;

    // Image placeholder box (stretches cleanly when user resizes card vertically).
    content_ops.push(DrawOp::RoundedRect {
        x: pad,
        y,
        w: inner_w,
        h: img_h,
        radius: m.image_radius,
        fill: Some(hsla_to_rgba(m.placeholder_bg)),
        stroke: None,
    });

    let label_color = hsla_to_rgba(style.tag);
    let label_lh = 13.0 * 1.35;
    let (lw, lh) = measure_text_block(&TextRasterSpec {
        text: "图片",
        mono: false,
        font_size: 13.0,
        font_weight: FontWeight::NORMAL.0,
        line_height: label_lh,
        color: label_color,
        max_width: None,
        spans: &[],
        scale: STANDARD_RASTER_SCALE,
    });
    content_ops.push(DrawOp::Text {
        x: pad + (inner_w - lw) * 0.5,
        y: y + (img_h - lh) * 0.5,
        max_width: None,
        clip_width: None,
        align_right_to: None,
        text: "图片".into(),
        mono: false,
        font_size: 13.0,
        font_weight: FontWeight::NORMAL.0,
        line_height: label_lh,
        color: label_color,
        spans: Vec::new(),
    });
    y += img_h;

    if !caption.is_empty() || !sub.is_empty() {
        y += m.block_gap;
        if !caption.is_empty() {
            content_ops.push(DrawOp::Text {
                x: meta_x,
                y,
                max_width: Some(meta_w),
                clip_width: None,
                align_right_to: None,
                text: caption.to_string(),
                mono: false,
                font_size: m.caption_size,
                font_weight: FontWeight::MEDIUM.0,
                line_height: m.caption_size * 1.35,
                color: hsla_to_rgba(style.text),
                spans: Vec::new(),
            });
            y += caption_h;
            if !sub.is_empty() {
                y += 4.0;
            }
        }
        if !sub.is_empty() {
            content_ops.push(DrawOp::Text {
                x: meta_x,
                y,
                max_width: Some(meta_w),
                clip_width: None,
                align_right_to: None,
                text: sub.to_string(),
                mono: false,
                font_size: m.sub_size,
                font_weight: FontWeight::NORMAL.0,
                line_height: m.sub_size * 1.35,
                color: hsla_to_rgba(style.tag),
                spans: Vec::new(),
            });
            let _ = sub_h;
        }
    }

    let mut ops = Vec::with_capacity(content_ops.len() + 1);
    ops.push(DrawOp::RoundedRect {
        x: 0.0,
        y: 0.0,
        w: node.w,
        h: world_h,
        radius: style.radius,
        fill: Some(hsla_to_rgba(style.bg)),
        stroke: style.border.map(|b| (hsla_to_rgba(b), 1.0)),
    });
    ops.extend(content_ops);

    CardPlan {
        world_w: node.w,
        world_h,
        content_h,
        rotation: node.rotation,
        corner_radius: style.radius,
        base_ops: ops.clone(),
        full_ops: ops,
        items: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn plan_code_card(
    node: &Node,
    lang: crate::model::CodeLang,
    code: &str,
    title: &str,
    file: &str,
    line_numbers: bool,
    code_lines: Option<&[Vec<CodeSpan>]>,
    template: &Template,
) -> CardPlan {
    let ct = &template.code_theme;
    let raw_lines: Vec<&str> = code.split('\n').collect();
    let line_h = ct.font_size * ct.line_height_ratio;
    let line_gap = 2.0_f32;

    let box_x = ct.code_margin;
    let box_y = ct.header_height + ct.code_margin;
    let box_w = (node.w - ct.code_margin * 2.0).max(40.0);
    let lines_total_h =
        raw_lines.len() as f32 * line_h + raw_lines.len().saturating_sub(1) as f32 * line_gap;
    let min_box_h = ct.code_pad_y * 2.0 + lines_total_h;
    let content_h = (box_y + min_box_h + ct.code_margin).ceil();
    let world_h = content_h.max(node.min_h).ceil();
    let box_h = (world_h - box_y - ct.code_margin).max(min_box_h);

    let mut base_ops = vec![
        // Outer dark shell
        DrawOp::RoundedRect {
            x: 0.0,
            y: 0.0,
            w: node.w,
            h: world_h,
            radius: ct.outer_radius,
            fill: Some(hsla_to_rgba(ct.outer_bg)),
            stroke: None,
        },
        // Header bottom divider
        DrawOp::HLine {
            x1: 0.0,
            x2: node.w,
            y: ct.header_height,
            color: hsla_to_rgba(ct.header_divider),
            width: 1.0,
        },
        // Inner code surface
        DrawOp::RoundedRect {
            x: box_x,
            y: box_y,
            w: box_w,
            h: box_h,
            radius: ct.code_radius,
            fill: Some(hsla_to_rgba(ct.code_bg)),
            stroke: None,
        },
    ];

    // Header text: title + file on the left, language badge right-aligned.
    let mut header_x = ct.header_pad_x;
    if !title.is_empty() {
        let lh = ct.title_size * 1.3;
        let color = hsla_to_rgba(ct.title_color);
        let (tw, th) = measure_text_block(&TextRasterSpec {
            text: title,
            mono: false,
            font_size: ct.title_size,
            font_weight: FontWeight::MEDIUM.0,
            line_height: lh,
            color,
            max_width: None,
            spans: &[],
            scale: STANDARD_RASTER_SCALE,
        });
        base_ops.push(DrawOp::Text {
            x: header_x,
            y: (ct.header_height - th) * 0.5,
            max_width: None,
            clip_width: None,
            align_right_to: None,
            text: title.to_string(),
            mono: false,
            font_size: ct.title_size,
            font_weight: FontWeight::MEDIUM.0,
            line_height: lh,
            color,
            spans: Vec::new(),
        });
        header_x += tw + 10.0;
    }
    if !file.is_empty() {
        let lh = ct.file_size * 1.3;
        let color = hsla_to_rgba(ct.file_color);
        let (_, fh) = measure_text_block(&TextRasterSpec {
            text: file,
            mono: true,
            font_size: ct.file_size,
            font_weight: FontWeight::NORMAL.0,
            line_height: lh,
            color,
            max_width: None,
            spans: &[],
            scale: STANDARD_RASTER_SCALE,
        });
        base_ops.push(DrawOp::Text {
            x: header_x,
            y: (ct.header_height - fh) * 0.5,
            max_width: None,
            clip_width: None,
            align_right_to: None,
            text: file.to_string(),
            mono: true,
            font_size: ct.file_size,
            font_weight: FontWeight::NORMAL.0,
            line_height: lh,
            color,
            spans: Vec::new(),
        });
    }
    {
        let lang_name = lang.display_name();
        let lh = ct.lang_size * 1.3;
        let color = hsla_to_rgba(ct.lang_color);
        let (_, lang_h) = measure_text_block(&TextRasterSpec {
            text: lang_name,
            mono: false,
            font_size: ct.lang_size,
            font_weight: FontWeight::NORMAL.0,
            line_height: lh,
            color,
            max_width: None,
            spans: &[],
            scale: STANDARD_RASTER_SCALE,
        });
        base_ops.push(DrawOp::Text {
            x: 0.0,
            y: (ct.header_height - lang_h) * 0.5,
            max_width: None,
            clip_width: None,
            align_right_to: Some(node.w - ct.header_pad_x),
            text: lang_name.to_string(),
            mono: false,
            font_size: ct.lang_size,
            font_weight: FontWeight::NORMAL.0,
            line_height: lh,
            color,
            spans: Vec::new(),
        });
    }

    // Per-line code items
    let row_x = box_x + ct.code_pad_x;
    let row_w = (box_w - ct.code_pad_x * 2.0).max(20.0);
    let code_x_off = if line_numbers { ct.line_number_width } else { 0.0 };
    let code_clip_w = (row_w - code_x_off).max(10.0);
    let num_color = hsla_to_rgba(ct.line_number_color);
    let default_code_color = hsla_to_rgba(ct.colors.default);

    let mut item_plans = Vec::with_capacity(raw_lines.len());
    for (line_idx, raw_line) in raw_lines.iter().enumerate() {
        let row_y = box_y + ct.code_pad_y + line_idx as f32 * (line_h + line_gap);
        let mut ops = Vec::with_capacity(2);
        if line_numbers {
            ops.push(DrawOp::Text {
                x: 0.0,
                y: 0.0,
                max_width: None,
                clip_width: None,
                align_right_to: Some((ct.line_number_width - 10.0).max(4.0)),
                text: format!("{}", line_idx + 1),
                mono: true,
                font_size: ct.font_size,
                font_weight: FontWeight::NORMAL.0,
                line_height: line_h,
                color: num_color,
                spans: Vec::new(),
            });
        }

        let spans: Vec<TextSpanStyle> = code_lines
            .and_then(|all| all.get(line_idx))
            .map(|line_spans| {
                line_spans
                    .iter()
                    .filter(|sp| sp.range.end <= raw_line.len())
                    .map(|sp| TextSpanStyle {
                        byte_range: sp.range.clone(),
                        color: Some(hsla_to_rgba(ct.colors.color_for(sp.kind))),
                        background: None,
                        bold: false,
                    })
                    .collect()
            })
            .unwrap_or_default();

        ops.push(DrawOp::Text {
            x: code_x_off,
            y: 0.0,
            max_width: None,
            clip_width: Some(code_clip_w),
            align_right_to: None,
            text: (*raw_line).to_string(),
            mono: true,
            font_size: ct.font_size,
            font_weight: FontWeight::NORMAL.0,
            line_height: line_h,
            color: default_code_color,
            spans,
        });

        item_plans.push(ItemPlan {
            x: row_x,
            y: row_y,
            w: row_w,
            h: line_h,
            ops,
        });
    }

    let full_ops = compose_full_ops(&base_ops, &item_plans);
    CardPlan {
        world_w: node.w,
        world_h,
        content_h,
        rotation: node.rotation,
        corner_radius: ct.outer_radius,
        base_ops,
        full_ops,
        items: item_plans,
    }
}

fn compose_full_ops(base_ops: &[DrawOp], items: &[ItemPlan]) -> Vec<DrawOp> {
    let mut out = base_ops.to_vec();
    for item in items {
        for op in &item.ops {
            out.push(offset_draw_op(op, item.x, item.y));
        }
    }
    out
}

fn offset_draw_op(op: &DrawOp, dx: f32, dy: f32) -> DrawOp {
    match op {
        DrawOp::RoundedRect {
            x,
            y,
            w,
            h,
            radius,
            fill,
            stroke,
        } => DrawOp::RoundedRect {
            x: x + dx,
            y: y + dy,
            w: *w,
            h: *h,
            radius: *radius,
            fill: *fill,
            stroke: *stroke,
        },
        DrawOp::HLine {
            x1,
            x2,
            y,
            color,
            width,
        } => DrawOp::HLine {
            x1: x1 + dx,
            x2: x2 + dx,
            y: y + dy,
            color: *color,
            width: *width,
        },
        DrawOp::Text {
            x,
            y,
            max_width,
            clip_width,
            align_right_to,
            text,
            mono,
            font_size,
            font_weight,
            line_height,
            color,
            spans,
        } => DrawOp::Text {
            x: x + dx,
            y: y + dy,
            max_width: *max_width,
            clip_width: *clip_width,
            align_right_to: align_right_to.map(|r| r + dx),
            text: text.clone(),
            mono: *mono,
            font_size: *font_size,
            font_weight: *font_weight,
            line_height: *line_height,
            color: *color,
            spans: spans.clone(),
        },
    }
}

fn build_inline_spans(
    input: &str,
    is_dark: bool,
    template: &Template,
) -> (String, Vec<TextSpanStyle>) {
    let parsed = parse_inline_markup(input);
    let code_bg = hsla_to_rgba(if is_dark {
        gpui::white().opacity(0.12)
    } else {
        template.inline_code_bg
    });
    let code_fg = hsla_to_rgba(if is_dark {
        template.code_theme.colors.keyword
    } else {
        template.inline_code_fg
    });

    let spans = parsed
        .spans
        .into_iter()
        .map(|span| match span.style {
            InlineStyle::Bold => TextSpanStyle {
                byte_range: span.range,
                color: None,
                background: None,
                bold: true,
            },
            InlineStyle::Code => TextSpanStyle {
                byte_range: span.range,
                color: Some(code_fg),
                background: Some(code_bg),
                bold: false,
            },
        })
        .collect();

    (parsed.text, spans)
}

fn hash_label(
    text: &str,
    mono: bool,
    font_size: f32,
    weight: f32,
    line_height: f32,
    rgba: [f32; 4],
    scale: f32,
) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    mono.hash(&mut h);
    font_size.to_bits().hash(&mut h);
    weight.to_bits().hash(&mut h);
    line_height.to_bits().hash(&mut h);
    scale.to_bits().hash(&mut h);
    for c in rgba {
        (c.clamp(0.0, 1.0) * 255.0).round().to_bits().hash(&mut h);
    }
    h.finish()
}

fn drop_baked_card(card: BakedCard, window: &mut Window) {
    let _ = window.drop_image(card.full.image);
    if let Some(base) = card.base {
        let _ = window.drop_image(base.image);
    }
    for item in card.items {
        let _ = window.drop_image(item.surface.image);
    }
}

/// Hash a node's visual appearance (excluding `x, y` position) so dragging never rebakes textures.
fn hash_node_visual_content(node: &Node, template: &Template) -> u64 {
    let mut h = DefaultHasher::new();
    template.id.hash(&mut h);
    node.w.to_bits().hash(&mut h);
    node.min_h.to_bits().hash(&mut h);
    node.rotation.to_bits().hash(&mut h);
    node.style.hash(&mut h);
    match &node.content {
        NodeContent::Text {
            size,
            tag,
            title,
            body,
            items,
            ..
        } => {
            0u8.hash(&mut h);
            size.hash(&mut h);
            tag.hash(&mut h);
            title.hash(&mut h);
            body.hash(&mut h);
            items.hash(&mut h);
        }
        NodeContent::Sticky { tag, title } => {
            1u8.hash(&mut h);
            tag.hash(&mut h);
            title.hash(&mut h);
        }
        NodeContent::Image {
            asset,
            caption,
            sub,
            ..
        } => {
            2u8.hash(&mut h);
            asset.hash(&mut h);
            caption.hash(&mut h);
            sub.hash(&mut h);
        }
        NodeContent::Code {
            lang,
            code,
            title,
            file,
            line_numbers,
            ..
        } => {
            3u8.hash(&mut h);
            lang.hash(&mut h);
            code.hash(&mut h);
            title.hash(&mut h);
            file.hash(&mut h);
            line_numbers.hash(&mut h);
        }
    }
    h.finish()
}
