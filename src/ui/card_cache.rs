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
use std::sync::Arc;

use gpui::{FontWeight, Hsla, RenderImage, Rgba, Window};

use crate::engine::{CodeSpan, InlineStyle, Rect, parse_inline_markup};
use crate::i18n::Lang;
use crate::model::{
    BarItem, Board, CardSurface, ImageFrame, MarkdownBlock, Node, NodeContent, NodeId, StyleId,
    TableColAlign, TextAlign, VideoFrame, parse_card_markdown, stat_value_font_size,
};
use crate::platform::{
    BakedSurface, DrawOp, DrawTextAlign, RasterizedText, TextRasterSpec, TextSpanStyle,
    measure_text_block, measure_text_block_with_span_rects, rasterize_surface,
    rasterize_text_block,
};
use crate::theme::Template;

/// Standard Retina baking scale (1:1 crisp up to 100% zoom on 2x Retina displays).
pub const STANDARD_RASTER_SCALE: f32 = 2.0;
/// High-zoom Retina baking scale lazily used for visible cards above `HIGH_ZOOM_THRESHOLD`
/// (3.0x stays crisp up to the 1.6x playback framing cap while using 44% less VRAM & CPU than 4.0x).
pub const HIGH_ZOOM_RASTER_SCALE: f32 = 3.0;
/// Camera zoom above which visible cards lazily upgrade to [`HIGH_ZOOM_RASTER_SCALE`].
pub const HIGH_ZOOM_THRESHOLD: f32 = 1.15;
/// Maximum number of `HighZoom` card textures retained simultaneously in RAM + GPU atlas.
/// Older `HighZoom` entries are evicted cleanly back to their lightweight `Standard` (2x) cache.
pub const MAX_HIGH_ZOOM_CARDS: usize = 8;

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

/// Baked card texture at one [`RasterTier`].
#[derive(Clone)]
pub struct BakedCard {
    pub world_w: f32,
    pub world_h: f32,
    pub rotation: f32,
    pub corner_radius: f32,
    /// Suppress play-mode rectangular box shadow and focus ring (true for [`CardSurface::Plain`]
    /// and [`VideoFrame::Seamless`]).
    pub suppress_box_chrome: bool,
    /// Optional local world-space image/video frame `(rect, corner_radius)` for upright media cards
    /// (painted directly via GPUI `window.paint_image`; `None` when already baked into a rotated surface).
    pub image_slot: Option<(Rect, f32)>,
    /// Always-populated card-local media rect `(rect, corner_radius)` for `Image` / `Video` cards,
    /// even when rotated (used to position edit-mode video preview badges accurately).
    pub media_slot: Option<(Rect, f32)>,
    /// Single unified Retina texture of the complete card chrome & text (`None` for upright
    /// frameless `VideoFrame::Seamless` cards that paint only live video/poster pixels).
    pub full: Option<BakedSurface>,
}

/// Self-contained rasterization job for baking a card's `HighZoom` surface on a background thread.
pub struct CardBakeJob {
    pub node_id: NodeId,
    pub content_hash: u64,
    world_w: f32,
    world_h: f32,
    rotation: f32,
    corner_radius: f32,
    suppress_box_chrome: bool,
    live_image_slot: Option<(Rect, f32)>,
    media_slot: Option<(Rect, f32)>,
    scale: f32,
    ops: Vec<DrawOp>,
}

impl CardBakeJob {
    /// Execute CoreText/CoreGraphics rasterization off the UI thread.
    pub fn execute(self) -> Option<BakedCard> {
        let full = if self.ops.is_empty() {
            None
        } else {
            Some(rasterize_surface(
                self.world_w,
                self.world_h,
                self.rotation,
                self.scale,
                &self.ops,
            )?)
        };
        Some(BakedCard {
            world_w: self.world_w,
            world_h: self.world_h,
            rotation: self.rotation,
            corner_radius: self.corner_radius,
            suppress_box_chrome: self.suppress_box_chrome,
            image_slot: self.live_image_slot,
            media_slot: self.media_slot,
            full,
        })
    }
}

struct CardPlan {
    world_w: f32,
    world_h: f32,
    /// Natural height required by the card's content before applying `node.min_h`.
    content_h: f32,
    rotation: f32,
    corner_radius: f32,
    suppress_box_chrome: bool,
    image_slot: Option<(Rect, f32)>,
    /// Card-local world-space hitboxes for clickable Markdown links `(rect, url)`.
    links: Vec<(Rect, String)>,
    ops: Vec<DrawOp>,
}

/// Public crate-internal card plan snapshot shared with offscreen board thumbnail rendering
/// so thumbnails render 100% identical real cards with zero duplicated layout code.
pub(crate) struct PlannedCard {
    pub world_w: f32,
    pub world_h: f32,
    pub rotation: f32,
    pub corner_radius: f32,
    pub has_opaque_surface: bool,
    pub image_slot: Option<(Rect, f32)>,
    pub ops: Vec<DrawOp>,
}

/// Lay out a single card into its exact declarative [`DrawOp`]s (reused by offscreen board snapshots).
pub(crate) fn plan_card_ops(
    node: &Node,
    template: &Template,
    code_lines: Option<&[Vec<CodeSpan>]>,
    image_dims: &HashMap<String, (u32, u32)>,
    lang: Lang,
) -> PlannedCard {
    let plan = build_card_plan(node, template, code_lines, image_dims, lang);
    let has_opaque_surface = match &node.content {
        NodeContent::Text { surface, .. } => matches!(surface, CardSurface::Solid),
        NodeContent::Video { frame, .. } => !matches!(frame, crate::model::VideoFrame::Seamless),
        NodeContent::Sticky { .. }
        | NodeContent::Image { .. }
        | NodeContent::Code { .. }
        | NodeContent::Stat { .. }
        | NodeContent::Bar { .. }
        | NodeContent::Stamp { .. } => true,
    };
    PlannedCard {
        world_w: plan.world_w,
        world_h: plan.world_h,
        rotation: plan.rotation,
        corner_radius: plan.corner_radius,
        has_opaque_surface,
        image_slot: plan.image_slot,
        ops: plan.ops,
    }
}

/// Session-wide cache of unified card plans, GPU card surfaces, and standalone label textures.
#[derive(Default)]
pub struct CardTextureCache {
    lang: Lang,
    plan_hashes: HashMap<NodeId, u64>,
    plans: HashMap<NodeId, CardPlan>,
    cards: HashMap<(NodeId, RasterTier), BakedCard>,
    /// Most-recently-used order for `HighZoom` card textures (newest at back) to bound VRAM/RAM.
    high_zoom_lru: Vec<NodeId>,
    labels: HashMap<u64, RasterizedText>,
}

impl CardTextureCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Update active UI language used for localized placeholders (e.g. empty image cards).
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    /// Natural minimum height required by `id`'s content (ignoring `node.min_h`).
    pub fn node_content_height(&self, id: NodeId) -> Option<f32> {
        self.plans.get(&id).map(|plan| plan.content_h)
    }

    /// Local world-space image frame `(rect, corner_radius)` for an `Image` card, if planned.
    pub fn node_image_slot(&self, id: NodeId) -> Option<(Rect, f32)> {
        self.plans.get(&id).and_then(|plan| plan.image_slot)
    }

    /// Card-local world-space clickable Markdown link hitboxes `(rect, url)` for `id`.
    pub fn node_links(&self, id: NodeId) -> &[(Rect, String)] {
        self.plans
            .get(&id)
            .map(|plan| plan.links.as_slice())
            .unwrap_or(&[])
    }

    /// Whether a card texture for `(id, tier)` is already baked in cache (zero rasterization).
    pub fn has_card(&self, id: NodeId, tier: RasterTier) -> bool {
        self.cards.contains_key(&(id, tier))
    }

    /// Number of currently cached `HighZoom` card textures.
    pub fn high_zoom_count(&self) -> usize {
        self.high_zoom_lru.len()
    }

    fn touch_high_zoom(&mut self, id: NodeId) {
        if let Some(pos) = self.high_zoom_lru.iter().position(|&nid| nid == id) {
            self.high_zoom_lru.remove(pos);
        }
        self.high_zoom_lru.push(id);
    }

    /// Evict least-recently-used `HighZoom` cards beyond [`MAX_HIGH_ZOOM_CARDS`], returning the
    /// evicted surfaces so the caller can release their GPU atlas slots via `window.drop_image`.
    pub fn take_excess_high_zoom(&mut self) -> Vec<BakedCard> {
        let mut evicted = Vec::new();
        while self.high_zoom_lru.len() > MAX_HIGH_ZOOM_CARDS {
            let old_id = self.high_zoom_lru.remove(0);
            if let Some(card) = self.cards.remove(&(old_id, RasterTier::HighZoom)) {
                evicted.push(card);
            }
        }
        evicted
    }

    /// Release excess `HighZoom` card textures from both CPU RAM and GPUI's `MetalAtlas`.
    pub fn prune_high_zoom(&mut self, window: &mut Window) {
        for card in self.take_excess_high_zoom() {
            drop_baked_card(card, window);
        }
    }

    /// Release all cached GPU textures from GPUI's `MetalAtlas`.
    pub fn clear(&mut self, window: &mut Window) {
        self.plan_hashes.clear();
        self.plans.clear();
        self.high_zoom_lru.clear();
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
        image_dims: &HashMap<String, (u32, u32)>,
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
            self.high_zoom_lru.retain(|&id| id != dead);
            for tier in [RasterTier::Standard, RasterTier::HighZoom] {
                if let Some(card) = self.cards.remove(&(dead, tier)) {
                    drop_baked_card(card, window);
                }
            }
        }

        // 2. Recompute plans only for new or content-modified nodes.
        let mut rects = HashMap::with_capacity(board.nodes.len());
        let lang = self.lang;
        for node in &board.nodes {
            let content_hash = hash_node_visual_content(node, template, image_dims, lang);
            let needs_rebuild = self.plan_hashes.get(&node.id) != Some(&content_hash);
            if needs_rebuild {
                self.plans.remove(&node.id);
                self.high_zoom_lru.retain(|&id| id != node.id);
                for tier in [RasterTier::Standard, RasterTier::HighZoom] {
                    if let Some(card) = self.cards.remove(&(node.id, tier)) {
                        drop_baked_card(card, window);
                    }
                }
                self.plan_hashes.insert(node.id, content_hash);
            }
            let plan = self.ensure_plan(node, template, highlight_cache, image_dims);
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
        image_dims: &HashMap<String, (u32, u32)>,
    ) -> HashMap<NodeId, Rect> {
        let mut rects = HashMap::with_capacity(board.nodes.len());
        let lang = self.lang;
        for node in &board.nodes {
            let content_hash = hash_node_visual_content(node, template, image_dims, lang);
            self.plan_hashes.insert(node.id, content_hash);
            let plan = self.ensure_plan(node, template, highlight_cache, image_dims);
            rects.insert(node.id, Rect::new(node.x, node.y, plan.world_w, plan.world_h));
        }
        rects
    }

    /// Look up an already-baked card surface without rasterizing, updating `HighZoom` LRU order.
    pub fn get_cached_card(&mut self, id: NodeId, tier: RasterTier) -> Option<&BakedCard> {
        let key = (id, tier);
        if !self.cards.contains_key(&key) {
            return None;
        }
        if tier == RasterTier::HighZoom {
            self.touch_high_zoom(id);
        }
        self.cards.get(&key)
    }

    /// Build a thread-safe [`CardBakeJob`] to rasterize `node` at `HighZoom` off the main thread.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_high_zoom_job(
        &mut self,
        node: &Node,
        template: &Template,
        highlight_cache: &HashMap<NodeId, Vec<Vec<CodeSpan>>>,
        image_dims: &HashMap<String, (u32, u32)>,
        rotated_image: Option<&Arc<RenderImage>>,
    ) -> Option<CardBakeJob> {
        let lang = self.lang;
        let content_hash = *self
            .plan_hashes
            .entry(node.id)
            .or_insert_with(|| hash_node_visual_content(node, template, image_dims, lang));
        self.ensure_plan(node, template, highlight_cache, image_dims);
        let plan = self.plans.get(&node.id)?;
        let (ops, live_image_slot) = if plan.rotation.abs() > 0.01
            && let (Some((slot, slot_radius)), Some(img)) = (plan.image_slot, rotated_image)
        {
            let mut ops = plan.ops.clone();
            ops.push(DrawOp::Image {
                x: slot.x,
                y: slot.y,
                w: slot.w,
                h: slot.h,
                radius: slot_radius,
                image: img.clone(),
            });
            (ops, None)
        } else {
            (plan.ops.clone(), plan.image_slot)
        };
        Some(CardBakeJob {
            node_id: node.id,
            content_hash,
            world_w: plan.world_w,
            world_h: plan.world_h,
            rotation: plan.rotation,
            corner_radius: plan.corner_radius,
            suppress_box_chrome: plan.suppress_box_chrome,
            live_image_slot,
            media_slot: plan.image_slot,
            scale: RasterTier::HighZoom.scale(),
            ops,
        })
    }

    /// Insert a background-baked `HighZoom` card if `node_id` still matches `content_hash`.
    /// Returns `true` when inserted; returns `false` and discards stale work after edits/reloads.
    pub fn insert_high_zoom_if_fresh(
        &mut self,
        node_id: NodeId,
        content_hash: u64,
        baked: BakedCard,
    ) -> bool {
        if self.plan_hashes.get(&node_id) != Some(&content_hash)
            || self.cards.contains_key(&(node_id, RasterTier::HighZoom))
        {
            return false;
        }
        self.cards.insert((node_id, RasterTier::HighZoom), baked);
        self.touch_high_zoom(node_id);
        true
    }

    /// Look up or lazily bake a card's GPU surface at the requested [`RasterTier`].
    #[allow(clippy::too_many_arguments)]
    pub fn get_or_bake_card(
        &mut self,
        node: &Node,
        tier: RasterTier,
        template: &Template,
        highlight_cache: &HashMap<NodeId, Vec<Vec<CodeSpan>>>,
        image_dims: &HashMap<String, (u32, u32)>,
        rotated_image: Option<&Arc<RenderImage>>,
    ) -> Option<&BakedCard> {
        self.ensure_plan(node, template, highlight_cache, image_dims);
        let key = (node.id, tier);

        if !self.cards.contains_key(&key) {
            let plan = self.plans.get(&node.id)?;
            let (full, live_image_slot) =
                if plan.rotation.abs() > 0.01
                    && let (Some((slot, slot_radius)), Some(img)) = (plan.image_slot, rotated_image)
                {
                    let mut ops = plan.ops.clone();
                    ops.push(DrawOp::Image {
                        x: slot.x,
                        y: slot.y,
                        w: slot.w,
                        h: slot.h,
                        radius: slot_radius,
                        image: img.clone(),
                    });
                    (
                        Some(rasterize_surface(
                            plan.world_w,
                            plan.world_h,
                            plan.rotation,
                            tier.scale(),
                            &ops,
                        )?),
                        None,
                    )
                } else {
                    let baked_opt = if plan.ops.is_empty() {
                        None
                    } else {
                        Some(rasterize_surface(
                            plan.world_w,
                            plan.world_h,
                            plan.rotation,
                            tier.scale(),
                            &plan.ops,
                        )?)
                    };
                    (baked_opt, plan.image_slot)
                };
            self.cards.insert(
                key,
                BakedCard {
                    world_w: plan.world_w,
                    world_h: plan.world_h,
                    rotation: plan.rotation,
                    corner_radius: plan.corner_radius,
                    suppress_box_chrome: plan.suppress_box_chrome,
                    image_slot: live_image_slot,
                    media_slot: plan.image_slot,
                    full,
                },
            );
        }

        if tier == RasterTier::HighZoom && self.cards.contains_key(&key) {
            self.touch_high_zoom(node.id);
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
        image_dims: &HashMap<String, (u32, u32)>,
    ) -> &CardPlan {
        let lang = self.lang;
        self.plans.entry(node.id).or_insert_with(|| {
            let code_lines = highlight_cache.get(&node.id).map(Vec::as_slice);
            build_card_plan(node, template, code_lines, image_dims, lang)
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
    image_dims: &HashMap<String, (u32, u32)>,
    lang: Lang,
) -> CardPlan {
    match &node.content {
        NodeContent::Text {
            size,
            surface,
            align,
            markdown,
        } => plan_text_card(node, *size, *surface, *align, markdown, template),
        NodeContent::Sticky { markdown } => plan_sticky_card(node, markdown, template),
        NodeContent::Image {
            asset,
            frame,
            markdown,
            ..
        } => {
            let dims = asset
                .as_deref()
                .and_then(|key| image_dims.get(key).copied());
            plan_image_card(node, *frame, markdown, dims, template, lang)
        }
        NodeContent::Code {
            lang,
            code,
            title,
            file,
            line_numbers,
            ..
        } => plan_code_card(node, *lang, code, title, file, *line_numbers, code_lines, template),
        NodeContent::Stat { label, value, note } => {
            plan_stat_card(node, label, value, note, template)
        }
        NodeContent::Bar { title, items } => plan_bar_card(node, title, items, template),
        NodeContent::Stamp { text } => plan_stamp_card(node, text, template),
        NodeContent::Video {
            poster,
            frame,
            markdown,
            ..
        } => {
            let dims = poster
                .as_deref()
                .and_then(|key| image_dims.get(key).copied());
            plan_video_card(node, *frame, markdown, dims, template, lang)
        }
    }
}

/// Shared layout parameters for rendering Markdown blocks inside `Text`, `Sticky`, and `Image` cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InlineCodeTone {
    Light,
    Dark,
    Accent,
}

impl InlineCodeTone {
    fn from_style(style: &crate::theme::CardStyleDef) -> Self {
        if style.id.as_str() == StyleId::ACCENT_ID {
            Self::Accent
        } else if style.bg.l < 0.45 {
            Self::Dark
        } else {
            Self::Light
        }
    }
}

struct MarkdownRenderMetrics {
    x: f32,
    start_y: f32,
    inner_w: f32,
    align: TextAlign,
    tag_size: f32,
    title_size: f32,
    title_weight: FontWeight,
    title_line_height: f32,
    body_size: f32,
    body_line_height: f32,
    list_line_height: f32,
    block_gap: f32,
    list_item_gap: f32,
    list_number_size: f32,
    list_number_width: f32,
    list_number_gap: f32,
    tag_color: [f32; 4],
    title_color: [f32; 4],
    body_color: [f32; 4],
    link_color: [f32; 4],
    num_color: [f32; 4],
    code_tone: InlineCodeTone,
}

/// Lay out `markdown` blocks into draw ops, returning `(ops, total_height, card_local_links)`.
fn layout_markdown_blocks(
    markdown: &str,
    m: &MarkdownRenderMetrics,
    template: &Template,
) -> (Vec<DrawOp>, f32, Vec<(Rect, String)>) {
    let mut base_ops = Vec::new();
    let mut links: Vec<(Rect, String)> = Vec::new();
    let mut y = m.start_y;
    let mut prev_was_list = false;
    let mut has_prev_block = false;

    let item_x_off = m.list_number_width + m.list_number_gap;
    let list_lh = m.body_size * m.list_line_height;
    let block_align = match m.align {
        TextAlign::Left => DrawTextAlign::Left,
        TextAlign::Center => DrawTextAlign::Center(m.inner_w),
    };

    for block in parse_card_markdown(markdown) {
        let is_list = matches!(
            block,
            MarkdownBlock::BulletItem { .. }
                | MarkdownBlock::OrderedItem { .. }
                | MarkdownBlock::ChecklistItem { .. }
        );
        if has_prev_block {
            if is_list && prev_was_list {
                y += m.list_item_gap;
            } else {
                y += m.block_gap;
            }
        }

        match block {
            MarkdownBlock::Tag(tag) => {
                let lh = m.tag_size * 1.35;
                let (_, h) = measure_text_block(&TextRasterSpec {
                    text: &tag,
                    mono: false,
                    font_size: m.tag_size,
                    font_weight: FontWeight::MEDIUM.0,
                    line_height: lh,
                    color: m.tag_color,
                    max_width: Some(m.inner_w),
                    spans: &[],
                    scale: STANDARD_RASTER_SCALE,
                });
                base_ops.push(DrawOp::Text {
                    x: m.x,
                    y,
                    max_width: Some(m.inner_w),
                    clip_width: None,
                    align: block_align,
                    text: tag,
                    mono: false,
                    font_size: m.tag_size,
                    font_weight: FontWeight::MEDIUM.0,
                    line_height: lh,
                    color: m.tag_color,
                    spans: Vec::new(),
                });
                y += h;
            }
            MarkdownBlock::Heading1(ref text)
            | MarkdownBlock::Heading2(ref text)
            | MarkdownBlock::Heading3(ref text) => {
                let font_size = match block {
                    MarkdownBlock::Heading1(_) => m.title_size,
                    MarkdownBlock::Heading2(_) => (m.title_size * 0.78).max(m.body_size + 1.5),
                    MarkdownBlock::Heading3(_) => (m.title_size * 0.64).max(m.body_size + 1.0),
                    _ => unreachable!(),
                };
                let lh = font_size * m.title_line_height;
                let (plain, spans, raw_links) =
                    build_inline_spans(text, m.title_color, m.link_color, m.code_tone, template);
                let query_ranges: Vec<_> = raw_links.iter().map(|(r, _)| r.clone()).collect();
                let (_, h, hit_rects) = measure_text_block_with_span_rects(
                    &TextRasterSpec {
                        text: &plain,
                        mono: false,
                        font_size,
                        font_weight: m.title_weight.0,
                        line_height: lh,
                        color: m.title_color,
                        max_width: Some(m.inner_w),
                        spans: &spans,
                        scale: STANDARD_RASTER_SCALE,
                    },
                    &query_ranges,
                    block_align,
                );
                for (q_idx, r) in hit_rects {
                    if let Some((_, url)) = raw_links.get(q_idx) {
                        links.push((Rect::new(m.x + r.x, y + r.y, r.w, r.h), url.clone()));
                    }
                }
                base_ops.push(DrawOp::Text {
                    x: m.x,
                    y,
                    max_width: Some(m.inner_w),
                    clip_width: None,
                    align: block_align,
                    text: plain,
                    mono: false,
                    font_size,
                    font_weight: m.title_weight.0,
                    line_height: lh,
                    color: m.title_color,
                    spans,
                });
                y += h;
            }
            MarkdownBlock::Divider => {
                let divider_color = [
                    m.tag_color[0],
                    m.tag_color[1],
                    m.tag_color[2],
                    (m.tag_color[3] * 0.28).clamp(0.14, 0.35),
                ];
                base_ops.push(DrawOp::HLine {
                    x1: m.x,
                    x2: m.x + m.inner_w,
                    y: y + 4.0,
                    color: divider_color,
                    width: 1.0,
                });
                y += 8.0;
            }
            MarkdownBlock::Table {
                headers,
                alignments,
                rows,
            } => {
                let col_count = headers.len().max(1);
                let col_gap = 12.0_f32;
                let col_w = ((m.inner_w - col_gap * (col_count.saturating_sub(1) as f32))
                    / col_count as f32)
                    .max(24.0);
                let tbl_font = (m.body_size - 1.5).clamp(13.0, 16.5);
                let tbl_lh = tbl_font * 1.4;

                let (head_rule, row_rule, head_fg, cell_fg) = match m.code_tone {
                    InlineCodeTone::Accent => (
                        [1.0, 1.0, 1.0, 0.36],
                        [1.0, 1.0, 1.0, 0.18],
                        [1.0, 1.0, 1.0, 0.90],
                        [1.0, 1.0, 1.0, 0.96],
                    ),
                    InlineCodeTone::Dark => (
                        [1.0, 1.0, 1.0, 0.18],
                        [1.0, 1.0, 1.0, 0.08],
                        m.tag_color,
                        m.body_color,
                    ),
                    InlineCodeTone::Light => (
                        [0.08, 0.08, 0.075, 0.16],
                        [0.08, 0.08, 0.075, 0.08],
                        m.tag_color,
                        m.body_color,
                    ),
                };

                let col_align_for = |c: usize| match alignments
                    .get(c)
                    .copied()
                    .unwrap_or(TableColAlign::Left)
                {
                    TableColAlign::Left => DrawTextAlign::Left,
                    TableColAlign::Center => DrawTextAlign::Center(col_w),
                    TableColAlign::Right => DrawTextAlign::Right(col_w),
                };

                // Header row (pure typography + crisp bottom hairline, no heavy box).
                let mut head_cells = Vec::with_capacity(col_count);
                let mut head_text_h = tbl_lh;
                for (c, cell) in headers.iter().enumerate() {
                    let (plain, spans, _) =
                        build_inline_spans(cell, head_fg, m.link_color, m.code_tone, template);
                    let (_, th) = measure_text_block(&TextRasterSpec {
                        text: &plain,
                        mono: false,
                        font_size: tbl_font,
                        font_weight: FontWeight::SEMIBOLD.0,
                        line_height: tbl_lh,
                        color: head_fg,
                        max_width: Some(col_w),
                        spans: &spans,
                        scale: STANDARD_RASTER_SCALE,
                    });
                    head_text_h = head_text_h.max(th);
                    head_cells.push((c, plain, spans, th));
                }
                let head_pad_top = 2.0_f32;
                let head_pad_bottom = 10.0_f32;
                let head_h = head_pad_top + head_text_h + head_pad_bottom;
                for (c, plain, spans, th) in head_cells {
                    let cx = m.x + c as f32 * (col_w + col_gap);
                    base_ops.push(DrawOp::Text {
                        x: cx,
                        y: y + head_pad_top + (head_text_h - th) * 0.5,
                        max_width: Some(col_w),
                        clip_width: None,
                        align: col_align_for(c),
                        text: plain,
                        mono: false,
                        font_size: tbl_font,
                        font_weight: FontWeight::SEMIBOLD.0,
                        line_height: tbl_lh,
                        color: head_fg,
                        spans,
                    });
                }
                y += head_h;
                base_ops.push(DrawOp::HLine {
                    x1: m.x,
                    x2: m.x + m.inner_w,
                    y,
                    color: head_rule,
                    width: 1.25,
                });

                // Data rows separated by subtle horizontal hairlines.
                let row_pad_y = 8.0_f32;
                for (r_idx, row) in rows.iter().enumerate() {
                    let mut row_cells = Vec::with_capacity(col_count);
                    let mut row_text_h = tbl_lh;
                    for (c, cell) in row.iter().take(col_count).enumerate() {
                        let (plain, spans, raw_links) =
                            build_inline_spans(cell, cell_fg, m.link_color, m.code_tone, template);
                        let query_ranges: Vec<_> =
                            raw_links.iter().map(|(r, _)| r.clone()).collect();
                        let align_mode = col_align_for(c);
                        let (_, th, hit_rects) = measure_text_block_with_span_rects(
                            &TextRasterSpec {
                                text: &plain,
                                mono: false,
                                font_size: tbl_font,
                                font_weight: FontWeight::MEDIUM.0,
                                line_height: tbl_lh,
                                color: cell_fg,
                                max_width: Some(col_w),
                                spans: &spans,
                                scale: STANDARD_RASTER_SCALE,
                            },
                            &query_ranges,
                            align_mode,
                        );
                        row_text_h = row_text_h.max(th);
                        row_cells.push((c, plain, spans, raw_links, th, hit_rects, align_mode));
                    }
                    let row_h = row_text_h + row_pad_y * 2.0;
                    for (c, plain, spans, raw_links, th, hit_rects, align_mode) in row_cells {
                        let cx = m.x + c as f32 * (col_w + col_gap);
                        let ty = y + (row_h - th) * 0.5;
                        for (q_idx, r) in hit_rects {
                            if let Some((_, url)) = raw_links.get(q_idx) {
                                links.push((
                                    Rect::new(cx + r.x, ty + r.y, r.w, r.h),
                                    url.clone(),
                                ));
                            }
                        }
                        base_ops.push(DrawOp::Text {
                            x: cx,
                            y: ty,
                            max_width: Some(col_w),
                            clip_width: None,
                            align: align_mode,
                            text: plain,
                            mono: false,
                            font_size: tbl_font,
                            font_weight: FontWeight::MEDIUM.0,
                            line_height: tbl_lh,
                            color: cell_fg,
                            spans,
                        });
                    }
                    y += row_h;
                    if r_idx + 1 < rows.len() {
                        base_ops.push(DrawOp::HLine {
                            x1: m.x,
                            x2: m.x + m.inner_w,
                            y,
                            color: row_rule,
                            width: 1.0,
                        });
                    }
                }
            }
            MarkdownBlock::Paragraph(body) => {
                let lh = m.body_size * m.body_line_height;
                let (plain, spans, raw_links) =
                    build_inline_spans(&body, m.body_color, m.link_color, m.code_tone, template);
                let query_ranges: Vec<_> = raw_links.iter().map(|(r, _)| r.clone()).collect();
                let (_, h, hit_rects) = measure_text_block_with_span_rects(
                    &TextRasterSpec {
                        text: &plain,
                        mono: false,
                        font_size: m.body_size,
                        font_weight: FontWeight::MEDIUM.0,
                        line_height: lh,
                        color: m.body_color,
                        max_width: Some(m.inner_w),
                        spans: &spans,
                        scale: STANDARD_RASTER_SCALE,
                    },
                    &query_ranges,
                    block_align,
                );
                for (q_idx, r) in hit_rects {
                    if let Some((_, url)) = raw_links.get(q_idx) {
                        links.push((Rect::new(m.x + r.x, y + r.y, r.w, r.h), url.clone()));
                    }
                }
                base_ops.push(DrawOp::Text {
                    x: m.x,
                    y,
                    max_width: Some(m.inner_w),
                    clip_width: None,
                    align: block_align,
                    text: plain,
                    mono: false,
                    font_size: m.body_size,
                    font_weight: FontWeight::MEDIUM.0,
                    line_height: lh,
                    color: m.body_color,
                    spans,
                });
                y += h;
            }
            MarkdownBlock::BulletItem { indent, text } => {
                let sub_indent = if indent > 0 { item_x_off } else { 0.0 };
                let row_item_w = (m.inner_w - sub_indent - item_x_off).max(20.0);
                let (plain, spans, raw_links) =
                    build_inline_spans(&text, m.body_color, m.link_color, m.code_tone, template);
                let query_ranges: Vec<_> = raw_links.iter().map(|(r, _)| r.clone()).collect();
                let (_, th, hit_rects) = measure_text_block_with_span_rects(
                    &TextRasterSpec {
                        text: &plain,
                        mono: false,
                        font_size: m.body_size,
                        font_weight: FontWeight::MEDIUM.0,
                        line_height: list_lh,
                        color: m.body_color,
                        max_width: Some(row_item_w),
                        spans: &spans,
                        scale: STANDARD_RASTER_SCALE,
                    },
                    &query_ranges,
                    DrawTextAlign::Left,
                );
                let row_h = th.max(list_lh);
                for (q_idx, r) in hit_rects {
                    if let Some((_, url)) = raw_links.get(q_idx) {
                        links.push((
                            Rect::new(m.x + sub_indent + item_x_off + r.x, y + r.y, r.w, r.h),
                            url.clone(),
                        ));
                    }
                }
                base_ops.push(DrawOp::Text {
                    x: m.x + sub_indent + 2.0,
                    y,
                    max_width: None,
                    clip_width: Some(m.list_number_width),
                    align: DrawTextAlign::Left,
                    text: if indent > 0 { "◦" } else { "•" }.into(),
                    mono: false,
                    font_size: m.body_size,
                    font_weight: FontWeight::SEMIBOLD.0,
                    line_height: list_lh,
                    color: m.num_color,
                    spans: Vec::new(),
                });
                base_ops.push(DrawOp::Text {
                    x: m.x + sub_indent + item_x_off,
                    y,
                    max_width: Some(row_item_w),
                    clip_width: None,
                    align: DrawTextAlign::Left,
                    text: plain,
                    mono: false,
                    font_size: m.body_size,
                    font_weight: FontWeight::MEDIUM.0,
                    line_height: list_lh,
                    color: m.body_color,
                    spans,
                });
                y += row_h;
            }
            MarkdownBlock::OrderedItem {
                indent,
                number,
                text,
            } => {
                let sub_indent = if indent > 0 { item_x_off } else { 0.0 };
                let row_item_w = (m.inner_w - sub_indent - item_x_off).max(20.0);
                let (plain, spans, raw_links) =
                    build_inline_spans(&text, m.body_color, m.link_color, m.code_tone, template);
                let query_ranges: Vec<_> = raw_links.iter().map(|(r, _)| r.clone()).collect();
                let (_, th, hit_rects) = measure_text_block_with_span_rects(
                    &TextRasterSpec {
                        text: &plain,
                        mono: false,
                        font_size: m.body_size,
                        font_weight: FontWeight::MEDIUM.0,
                        line_height: list_lh,
                        color: m.body_color,
                        max_width: Some(row_item_w),
                        spans: &spans,
                        scale: STANDARD_RASTER_SCALE,
                    },
                    &query_ranges,
                    DrawTextAlign::Left,
                );
                let row_h = th.max(list_lh);
                for (q_idx, r) in hit_rects {
                    if let Some((_, url)) = raw_links.get(q_idx) {
                        links.push((
                            Rect::new(m.x + sub_indent + item_x_off + r.x, y + r.y, r.w, r.h),
                            url.clone(),
                        ));
                    }
                }
                base_ops.push(DrawOp::Text {
                    x: m.x + sub_indent,
                    y: y + 0.5,
                    max_width: None,
                    clip_width: Some(m.list_number_width),
                    align: DrawTextAlign::Left,
                    text: format!("{number}"),
                    mono: false,
                    font_size: m.list_number_size,
                    font_weight: FontWeight::SEMIBOLD.0,
                    line_height: list_lh,
                    color: m.num_color,
                    spans: Vec::new(),
                });
                base_ops.push(DrawOp::Text {
                    x: m.x + sub_indent + item_x_off,
                    y,
                    max_width: Some(row_item_w),
                    clip_width: None,
                    align: DrawTextAlign::Left,
                    text: plain,
                    mono: false,
                    font_size: m.body_size,
                    font_weight: FontWeight::MEDIUM.0,
                    line_height: list_lh,
                    color: m.body_color,
                    spans,
                });
                y += row_h;
            }
            MarkdownBlock::ChecklistItem {
                indent,
                checked,
                text,
            } => {
                let sub_indent = if indent > 0 { item_x_off } else { 0.0 };
                let row_item_w = (m.inner_w - sub_indent - item_x_off).max(20.0);
                let text_color = if checked {
                    [
                        m.body_color[0],
                        m.body_color[1],
                        m.body_color[2],
                        m.body_color[3] * 0.65,
                    ]
                } else {
                    m.body_color
                };
                let check_link_color = if checked {
                    [
                        m.link_color[0],
                        m.link_color[1],
                        m.link_color[2],
                        m.link_color[3] * 0.72,
                    ]
                } else {
                    m.link_color
                };
                let (plain, spans, raw_links) =
                    build_inline_spans(&text, text_color, check_link_color, m.code_tone, template);
                let query_ranges: Vec<_> = raw_links.iter().map(|(r, _)| r.clone()).collect();
                let (_, th, hit_rects) = measure_text_block_with_span_rects(
                    &TextRasterSpec {
                        text: &plain,
                        mono: false,
                        font_size: m.body_size,
                        font_weight: FontWeight::MEDIUM.0,
                        line_height: list_lh,
                        color: text_color,
                        max_width: Some(row_item_w),
                        spans: &spans,
                        scale: STANDARD_RASTER_SCALE,
                    },
                    &query_ranges,
                    DrawTextAlign::Left,
                );
                let row_h = th.max(list_lh);
                for (q_idx, r) in hit_rects {
                    if let Some((_, url)) = raw_links.get(q_idx) {
                        links.push((
                            Rect::new(m.x + sub_indent + item_x_off + r.x, y + r.y, r.w, r.h),
                            url.clone(),
                        ));
                    }
                }

                let box_sz = (m.body_size * 0.80).clamp(12.5, 15.0);
                let box_y = y + (list_lh - box_sz) * 0.5;
                if checked {
                    base_ops.push(DrawOp::RoundedRect {
                        x: m.x + sub_indent,
                        y: box_y,
                        w: box_sz,
                        h: box_sz,
                        radius: 3.5,
                        fill: Some(m.num_color),
                        stroke: None,
                    });
                    let check_fg = match m.code_tone {
                        InlineCodeTone::Accent => {
                            hsla_to_rgba(template.card_style(&StyleId::accent()).bg)
                        }
                        InlineCodeTone::Dark => [0.09, 0.086, 0.078, 1.0],
                        InlineCodeTone::Light => [1.0, 1.0, 1.0, 1.0],
                    };
                    let check_size = (box_sz * 0.72).max(9.0);
                    base_ops.push(DrawOp::Text {
                        x: m.x + sub_indent + (box_sz - check_size * 0.72) * 0.5,
                        y: box_y + (box_sz - check_size) * 0.5 - 0.5,
                        max_width: None,
                        clip_width: Some(box_sz),
                        align: DrawTextAlign::Left,
                        text: "✓".into(),
                        mono: false,
                        font_size: check_size,
                        font_weight: FontWeight::BOLD.0,
                        line_height: check_size,
                        color: check_fg,
                        spans: Vec::new(),
                    });
                } else {
                    let stroke_col = [
                        m.tag_color[0],
                        m.tag_color[1],
                        m.tag_color[2],
                        (m.tag_color[3] * 0.65).max(0.4),
                    ];
                    base_ops.push(DrawOp::RoundedRect {
                        x: m.x + sub_indent,
                        y: box_y,
                        w: box_sz,
                        h: box_sz,
                        radius: 3.5,
                        fill: None,
                        stroke: Some((stroke_col, 1.5)),
                    });
                }

                base_ops.push(DrawOp::Text {
                    x: m.x + sub_indent + item_x_off,
                    y,
                    max_width: Some(row_item_w),
                    clip_width: None,
                    align: DrawTextAlign::Left,
                    text: plain,
                    mono: false,
                    font_size: m.body_size,
                    font_weight: FontWeight::MEDIUM.0,
                    line_height: list_lh,
                    color: text_color,
                    spans,
                });
                y += row_h;
            }
        }

        has_prev_block = true;
        prev_was_list = is_list;
    }

    (base_ops, (y - m.start_y).max(0.0), links)
}

fn plan_text_card(
    node: &Node,
    size: crate::model::TextSize,
    surface: CardSurface,
    align: TextAlign,
    markdown: &str,
    template: &Template,
) -> CardPlan {
    let surf = template.resolve_text_surface(&node.style, surface);
    let m = &template.text_metrics;
    let preset = m.preset(size);
    let (pad_l, pad_r, pad_y) = surface.paddings(preset.padding);
    let inner_w = (node.w - pad_l - pad_r).max(20.0);
    let code_tone = if surf.is_accent_solid {
        InlineCodeTone::Accent
    } else if surf.is_dark_surface {
        InlineCodeTone::Dark
    } else {
        InlineCodeTone::Light
    };

    let (content_ops, blocks_h, links) = layout_markdown_blocks(
        markdown,
        &MarkdownRenderMetrics {
            x: pad_l,
            start_y: pad_y,
            inner_w,
            align,
            tag_size: m.tag_size,
            title_size: preset.title_size,
            title_weight: FontWeight::SEMIBOLD,
            title_line_height: m.title_line_height,
            body_size: preset.body_size,
            body_line_height: m.body_line_height,
            list_line_height: m.list_line_height,
            block_gap: m.block_gap,
            list_item_gap: m.list_item_gap,
            list_number_size: m.list_number_size,
            list_number_width: m.list_number_width,
            list_number_gap: m.list_number_gap,
            tag_color: hsla_to_rgba(surf.tag),
            title_color: hsla_to_rgba(surf.text),
            body_color: hsla_to_rgba(surf.body),
            link_color: hsla_to_rgba(surf.link),
            num_color: hsla_to_rgba(surf.list_marker),
            code_tone,
        },
        template,
    );

    let content_h = (pad_y + blocks_h + pad_y).ceil();
    let world_h = content_h.max(node.min_h).ceil();
    let mut ops = Vec::with_capacity(content_ops.len() + 2);
    if surf.bg.is_some() || surf.border.is_some() {
        ops.push(DrawOp::RoundedRect {
            x: 0.0,
            y: 0.0,
            w: node.w,
            h: world_h,
            radius: surf.radius,
            fill: surf.bg.map(hsla_to_rgba),
            stroke: surf.border.map(|(b, w)| (hsla_to_rgba(b), w)),
        });
    }
    ops.extend(content_ops);

    CardPlan {
        world_w: node.w,
        world_h,
        content_h,
        rotation: node.rotation,
        corner_radius: surf.radius,
        suppress_box_chrome: surf.suppress_box_chrome,
        image_slot: None,
        links,
        ops,
    }
}

fn plan_sticky_card(node: &Node, markdown: &str, template: &Template) -> CardPlan {
    let style = template.card_style(&node.style);
    let m = &template.sticky_metrics;
    let tm = &template.text_metrics;
    let pad = m.padding;
    let inner_w = (node.w - pad * 2.0).max(20.0);

    let (content_ops, blocks_h, links) = layout_markdown_blocks(
        markdown,
        &MarkdownRenderMetrics {
            x: pad,
            start_y: pad,
            inner_w,
            align: TextAlign::Left,
            tag_size: tm.tag_size,
            title_size: m.title_size,
            title_weight: FontWeight::SEMIBOLD,
            title_line_height: m.title_line_height,
            body_size: 16.0,
            body_line_height: 1.5,
            list_line_height: 1.45,
            block_gap: m.block_gap,
            list_item_gap: 6.0,
            list_number_size: tm.list_number_size,
            list_number_width: tm.list_number_width,
            list_number_gap: tm.list_number_gap,
            tag_color: hsla_to_rgba(style.tag),
            title_color: hsla_to_rgba(style.text),
            body_color: hsla_to_rgba(style.body),
            link_color: hsla_to_rgba(style.link),
            num_color: hsla_to_rgba(if style.id.as_str() == StyleId::ACCENT_ID {
                style.text.opacity(0.85)
            } else {
                style.tag
            }),
            code_tone: InlineCodeTone::from_style(style),
        },
        template,
    );

    let content_h = (pad + blocks_h + pad).ceil();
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
        suppress_box_chrome: false,
        image_slot: None,
        links,
        ops,
    }
}

fn plan_stat_card(
    node: &Node,
    label: &str,
    value: &str,
    note: &str,
    template: &Template,
) -> CardPlan {
    let style = template.card_style(&node.style);
    let pad_x = 26.0_f32;
    let pad_y = 22.0_f32;
    let inner_w = (node.w - pad_x * 2.0).max(60.0);
    let is_accent = style.id.as_str() == StyleId::ACCENT_ID;

    let label_color = hsla_to_rgba(if is_accent {
        style.text.opacity(0.84)
    } else {
        style.tag
    });
    let value_color = hsla_to_rgba(style.text);
    let note_color = hsla_to_rgba(if is_accent {
        style.text.opacity(0.86)
    } else {
        style.body
    });

    let mut content_ops = Vec::new();
    let mut y = pad_y;

    let label_t = label.trim();
    if !label_t.is_empty() {
        let lh = 13.0 * 1.35;
        let (_, h) = measure_text_block(&TextRasterSpec {
            text: label_t,
            mono: false,
            font_size: 13.0,
            font_weight: FontWeight::SEMIBOLD.0,
            line_height: lh,
            color: label_color,
            max_width: Some(inner_w),
            spans: &[],
            scale: STANDARD_RASTER_SCALE,
        });
        content_ops.push(DrawOp::Text {
            x: pad_x,
            y,
            max_width: Some(inner_w),
            clip_width: None,
            align: DrawTextAlign::Left,
            text: label_t.to_string(),
            mono: false,
            font_size: 13.0,
            font_weight: FontWeight::SEMIBOLD.0,
            line_height: lh,
            color: label_color,
            spans: Vec::new(),
        });
        y += h + 8.0;
    }

    let val_t = value.trim();
    let val_display = if val_t.is_empty() { "—" } else { val_t };
    let val_sz = stat_value_font_size(val_display, node.w);
    let val_lh = val_sz * 1.08;
    let val_col = if val_t.is_empty() {
        label_color
    } else {
        value_color
    };
    let (_, val_h) = measure_text_block(&TextRasterSpec {
        text: val_display,
        mono: false,
        font_size: val_sz,
        font_weight: FontWeight::BOLD.0,
        line_height: val_lh,
        color: val_col,
        max_width: Some(inner_w),
        spans: &[],
        scale: STANDARD_RASTER_SCALE,
    });
    content_ops.push(DrawOp::Text {
        x: pad_x,
        y,
        max_width: Some(inner_w),
        clip_width: None,
        align: DrawTextAlign::Left,
        text: val_display.to_string(),
        mono: false,
        font_size: val_sz,
        font_weight: FontWeight::BOLD.0,
        line_height: val_lh,
        color: val_col,
        spans: Vec::new(),
    });
    y += val_h;

    let note_t = note.trim();
    if !note_t.is_empty() {
        y += 10.0;
        let note_lh = 13.5 * 1.45;
        let (_, note_h) = measure_text_block(&TextRasterSpec {
            text: note_t,
            mono: false,
            font_size: 13.5,
            font_weight: FontWeight::NORMAL.0,
            line_height: note_lh,
            color: note_color,
            max_width: Some(inner_w),
            spans: &[],
            scale: STANDARD_RASTER_SCALE,
        });
        content_ops.push(DrawOp::Text {
            x: pad_x,
            y,
            max_width: Some(inner_w),
            clip_width: None,
            align: DrawTextAlign::Left,
            text: note_t.to_string(),
            mono: false,
            font_size: 13.5,
            font_weight: FontWeight::NORMAL.0,
            line_height: note_lh,
            color: note_color,
            spans: Vec::new(),
        });
        y += note_h;
    }

    let content_h = (y + pad_y).ceil();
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
        suppress_box_chrome: false,
        image_slot: None,
        links: Vec::new(),
        ops,
    }
}

fn plan_bar_card(node: &Node, title: &str, items: &[BarItem], template: &Template) -> CardPlan {
    let style = template.card_style(&node.style);
    let pad_x = 24.0_f32;
    let pad_y = 22.0_f32;
    let inner_w = (node.w - pad_x * 2.0).max(80.0);
    let is_accent = style.id.as_str() == StyleId::ACCENT_ID;
    let is_dark_card = style.bg.l < 0.45;

    let title_color = hsla_to_rgba(style.text);
    let label_color = hsla_to_rgba(style.text);
    let value_color = hsla_to_rgba(if is_accent {
        style.text.opacity(0.92)
    } else {
        style.body
    });
    let track_rgba = hsla_to_rgba(if is_accent {
        gpui::white().opacity(0.24)
    } else if is_dark_card {
        gpui::white().opacity(0.11)
    } else {
        gpui::black().opacity(0.065)
    });
    let lead_fill_hsla = if is_accent {
        gpui::white().opacity(0.95)
    } else {
        style.focus_ring
    };
    let lead_fill_rgba = hsla_to_rgba(lead_fill_hsla);
    let sub_fill_rgba = hsla_to_rgba(if is_accent {
        gpui::white().opacity(0.62)
    } else {
        lead_fill_hsla.opacity(0.52)
    });

    let mut content_ops = Vec::new();
    let mut y = pad_y;

    let title_t = title.trim();
    if !title_t.is_empty() {
        let title_lh = 16.0 * 1.35;
        let (_, th) = measure_text_block(&TextRasterSpec {
            text: title_t,
            mono: false,
            font_size: 16.0,
            font_weight: FontWeight::SEMIBOLD.0,
            line_height: title_lh,
            color: title_color,
            max_width: Some(inner_w),
            spans: &[],
            scale: STANDARD_RASTER_SCALE,
        });
        content_ops.push(DrawOp::Text {
            x: pad_x,
            y,
            max_width: Some(inner_w),
            clip_width: None,
            align: DrawTextAlign::Left,
            text: title_t.to_string(),
            mono: false,
            font_size: 16.0,
            font_weight: FontWeight::SEMIBOLD.0,
            line_height: title_lh,
            color: title_color,
            spans: Vec::new(),
        });
        y += th + 14.0;
    }

    let max_val = items
        .iter()
        .map(|i| i.value.max(0.0))
        .fold(0.0_f32, f32::max);

    if items.is_empty() {
        content_ops.push(DrawOp::RoundedRect {
            x: pad_x,
            y: y + 18.0,
            w: inner_w,
            h: 10.0,
            radius: 5.0,
            fill: Some(track_rgba),
            stroke: None,
        });
        y += 34.0;
    } else {
        let label_lh = 13.5 * 1.35;
        let val_lh = 13.0 * 1.35;
        for (idx, item) in items.iter().enumerate() {
            if idx > 0 {
                y += 12.0;
            }
            let ratio = if max_val > 0.0 {
                (item.value.max(0.0) / max_val).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let is_leader = max_val > 0.0 && (item.value.max(0.0) - max_val).abs() <= max_val * 0.001;
            let disp = item.display_text();
            let (disp_w, disp_h) = measure_text_block(&TextRasterSpec {
                text: &disp,
                mono: false,
                font_size: 13.0,
                font_weight: FontWeight::SEMIBOLD.0,
                line_height: val_lh,
                color: if is_leader { title_color } else { value_color },
                max_width: None,
                spans: &[],
                scale: STANDARD_RASTER_SCALE,
            });
            let label_max_w = (inner_w - disp_w - 10.0).max(40.0);
            let lbl = item.label.trim();
            let (_, lbl_h) = if lbl.is_empty() {
                (0.0, label_lh)
            } else {
                measure_text_block(&TextRasterSpec {
                    text: lbl,
                    mono: false,
                    font_size: 13.5,
                    font_weight: if is_leader {
                        FontWeight::SEMIBOLD.0
                    } else {
                        FontWeight::MEDIUM.0
                    },
                    line_height: label_lh,
                    color: label_color,
                    max_width: Some(label_max_w),
                    spans: &[],
                    scale: STANDARD_RASTER_SCALE,
                })
            };
            if !lbl.is_empty() {
                content_ops.push(DrawOp::Text {
                    x: pad_x,
                    y,
                    max_width: Some(label_max_w),
                    clip_width: Some(label_max_w),
                    align: DrawTextAlign::Left,
                    text: lbl.to_string(),
                    mono: false,
                    font_size: 13.5,
                    font_weight: if is_leader {
                        FontWeight::SEMIBOLD.0
                    } else {
                        FontWeight::MEDIUM.0
                    },
                    line_height: label_lh,
                    color: label_color,
                    spans: Vec::new(),
                });
            }
            content_ops.push(DrawOp::Text {
                x: pad_x + (inner_w - disp_w).max(0.0),
                y: y + 0.5,
                max_width: None,
                clip_width: None,
                align: DrawTextAlign::Left,
                text: disp,
                mono: false,
                font_size: 13.0,
                font_weight: FontWeight::SEMIBOLD.0,
                line_height: val_lh,
                color: if is_leader { title_color } else { value_color },
                spans: Vec::new(),
            });

            let bar_y = y + lbl_h.max(disp_h) + 6.0;
            content_ops.push(DrawOp::RoundedRect {
                x: pad_x,
                y: bar_y,
                w: inner_w,
                h: 10.0,
                radius: 5.0,
                fill: Some(track_rgba),
                stroke: None,
            });
            if ratio > 0.0 {
                let fill_w = (inner_w * ratio).clamp(10.0, inner_w);
                content_ops.push(DrawOp::RoundedRect {
                    x: pad_x,
                    y: bar_y,
                    w: fill_w,
                    h: 10.0,
                    radius: 5.0,
                    fill: Some(if is_leader {
                        lead_fill_rgba
                    } else {
                        sub_fill_rgba
                    }),
                    stroke: None,
                });
            }
            y = bar_y + 10.0;
        }
    }

    let content_h = (y + pad_y).ceil();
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
        suppress_box_chrome: false,
        image_slot: None,
        links: Vec::new(),
        ops,
    }
}

fn plan_stamp_card(node: &Node, text: &str, template: &Template) -> CardPlan {
    let style = template.card_style(&node.style);
    let pad_x = 18.0_f32;
    let pad_y = 9.5_f32;
    let inner_w = (node.w - pad_x * 2.0).max(40.0);
    let label = if text.trim().is_empty() {
        "STAMP"
    } else {
        text.trim()
    };
    let text_color = hsla_to_rgba(if text.trim().is_empty() {
        style.text.opacity(0.55)
    } else {
        style.text
    });
    let lh = 14.5 * 1.25;
    let (_, text_h) = measure_text_block(&TextRasterSpec {
        text: label,
        mono: false,
        font_size: 14.5,
        font_weight: FontWeight::BOLD.0,
        line_height: lh,
        color: text_color,
        max_width: Some(inner_w),
        spans: &[],
        scale: STANDARD_RASTER_SCALE,
    });
    let content_h = (pad_y * 2.0 + text_h).ceil().max(36.0);
    let world_h = content_h.max(node.min_h).ceil();
    let pill_radius = (world_h * 0.5).min(22.0);
    let border_stroke = style
        .border
        .map(|b| (hsla_to_rgba(b), 1.5))
        .or_else(|| Some((hsla_to_rgba(style.text.opacity(0.24)), 1.25)));

    let text_y = ((world_h - text_h) * 0.5).max(pad_y * 0.5);
    let ops = vec![
        DrawOp::RoundedRect {
            x: 0.0,
            y: 0.0,
            w: node.w,
            h: world_h,
            radius: pill_radius,
            fill: Some(hsla_to_rgba(style.bg)),
            stroke: border_stroke,
        },
        DrawOp::Text {
            x: pad_x,
            y: text_y,
            max_width: Some(inner_w),
            clip_width: Some(inner_w),
            align: DrawTextAlign::Center(inner_w),
            text: label.to_string(),
            mono: false,
            font_size: 14.5,
            font_weight: FontWeight::BOLD.0,
            line_height: lh,
            color: text_color,
            spans: Vec::new(),
        },
    ];

    CardPlan {
        world_w: node.w,
        world_h,
        content_h,
        rotation: node.rotation,
        corner_radius: pill_radius,
        suppress_box_chrome: false,
        image_slot: None,
        links: Vec::new(),
        ops,
    }
}

fn plan_image_card(
    node: &Node,
    frame: ImageFrame,
    markdown: &str,
    image_dims: Option<(u32, u32)>,
    template: &Template,
    lang: Lang,
) -> CardPlan {
    let style = template.card_style(&node.style);
    let m = &template.image_metrics;
    let tm = &template.text_metrics;
    let (pad_x, top_y, _, _, _) = frame.geometry(m.padding, style.radius, m.image_radius, false);
    let inner_w = (node.w - pad_x * 2.0).max(20.0);
    let meta_x = pad_x + 6.0;
    let meta_w = (inner_w - 12.0).max(20.0);

    let md_metrics = MarkdownRenderMetrics {
        x: meta_x,
        start_y: 0.0,
        inner_w: meta_w,
        align: TextAlign::Left,
        tag_size: tm.tag_size,
        title_size: m.caption_size,
        title_weight: FontWeight::SEMIBOLD,
        title_line_height: 1.35,
        body_size: m.sub_size,
        body_line_height: 1.4,
        list_line_height: 1.4,
        block_gap: 5.0,
        list_item_gap: 4.0,
        list_number_size: 12.5,
        list_number_width: 16.0,
        list_number_gap: 6.0,
        tag_color: hsla_to_rgba(style.tag),
        title_color: hsla_to_rgba(style.text),
        body_color: hsla_to_rgba(style.body),
        link_color: hsla_to_rgba(style.link),
        num_color: hsla_to_rgba(if style.id.as_str() == StyleId::ACCENT_ID {
            style.text.opacity(0.85)
        } else {
            style.tag
        }),
        code_tone: InlineCodeTone::from_style(style),
    };

    // Measure Markdown caption block first so stretching `min_h` expands the image box cleanly.
    let (raw_md_ops, md_h, raw_md_links) = layout_markdown_blocks(markdown, &md_metrics, template);
    let has_caption = md_h > 0.0;
    let (_, _, bottom_pad, outer_radius, img_radius) =
        frame.geometry(m.padding, style.radius, m.image_radius, has_caption);
    let meta_total_h = if has_caption {
        m.block_gap + md_h + 4.0
    } else {
        0.0
    };

    let natural_img_h = match image_dims {
        Some((iw, ih)) if iw > 0 && ih > 0 => (inner_w * (ih as f32 / iw as f32)).clamp(120.0, 960.0),
        _ => m.image_height,
    };
    let content_h = (top_y + natural_img_h + meta_total_h + bottom_pad).ceil();
    let world_h = content_h.max(node.min_h).ceil();
    let img_h = (world_h - top_y - bottom_pad - meta_total_h).max(natural_img_h);

    let mut content_ops = Vec::new();
    let mut y = top_y;

    // Minimal macOS window title bar chrome for `ImageFrame::Window`.
    if frame == ImageFrame::Window {
        let divider = hsla_to_rgba(style.border.unwrap_or_else(|| style.text.opacity(0.14)));
        content_ops.push(DrawOp::HLine {
            x1: 0.0,
            x2: node.w,
            y: ImageFrame::WINDOW_HEADER_H,
            color: divider,
            width: 1.0,
        });
        let dot_y = (ImageFrame::WINDOW_HEADER_H - 9.0) * 0.5;
        for (idx, dot_rgba) in [
            [0.98, 0.37, 0.34, 0.85],
            [0.99, 0.74, 0.18, 0.85],
            [0.16, 0.78, 0.25, 0.85],
        ]
        .into_iter()
        .enumerate()
        {
            content_ops.push(DrawOp::RoundedRect {
                x: 12.0 + idx as f32 * 14.0,
                y: dot_y,
                w: 9.0,
                h: 9.0,
                radius: 4.5,
                fill: Some(dot_rgba),
                stroke: None,
            });
        }
    }

    // Only draw the placeholder box when no real user image is loaded; loaded images paint
    // directly via GPUI `window.paint_image` (or baked into CoreGraphics when rotated).
    if image_dims.is_none() {
        content_ops.push(DrawOp::RoundedRect {
            x: pad_x,
            y,
            w: inner_w,
            h: img_h,
            radius: img_radius,
            fill: Some(hsla_to_rgba(m.placeholder_bg)),
            stroke: None,
        });
        let placeholder = lang.inline_image_placeholder();
        let label_color = hsla_to_rgba(template.card_style(&StyleId::default_slot()).tag);
        let label_lh = 13.0 * 1.35;
        let (lw, lh) = measure_text_block(&TextRasterSpec {
            text: placeholder,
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
            x: pad_x + (inner_w - lw) * 0.5,
            y: y + (img_h - lh) * 0.5,
            max_width: None,
            clip_width: None,
            align: DrawTextAlign::Left,
            text: placeholder.into(),
            mono: false,
            font_size: 13.0,
            font_weight: FontWeight::NORMAL.0,
            line_height: label_lh,
            color: label_color,
            spans: Vec::new(),
        });
    }
    let image_slot = Some((Rect::new(pad_x, y, inner_w, img_h), img_radius));
    y += img_h;

    let mut links = Vec::new();
    if md_h > 0.0 {
        let md_y = y + m.block_gap;
        for op in raw_md_ops {
            content_ops.push(offset_draw_op(&op, 0.0, md_y));
        }
        for (rect, url) in raw_md_links {
            links.push((
                Rect::new(rect.x, rect.y + md_y, rect.w, rect.h),
                url,
            ));
        }
    }

    let outer_stroke = match frame {
        ImageFrame::None => style.border.map(|b| (hsla_to_rgba(b), 1.0)),
        ImageFrame::Window | ImageFrame::Polaroid => Some((
            hsla_to_rgba(style.border.unwrap_or_else(|| style.text.opacity(0.14))),
            1.0,
        )),
    };
    let mut ops = Vec::with_capacity(content_ops.len() + 1);
    ops.push(DrawOp::RoundedRect {
        x: 0.0,
        y: 0.0,
        w: node.w,
        h: world_h,
        radius: outer_radius,
        fill: Some(hsla_to_rgba(style.bg)),
        stroke: outer_stroke,
    });
    ops.extend(content_ops);

    CardPlan {
        world_w: node.w,
        world_h,
        content_h,
        rotation: node.rotation,
        corner_radius: outer_radius,
        suppress_box_chrome: false,
        image_slot,
        links,
        ops,
    }
}

/// Subtle corner rounding used by `VideoFrame::Seamless` so video pixels melt cleanly into the canvas.
pub fn seamless_video_corner_radius(template: &Template, style_id: &StyleId) -> f32 {
    12.0_f32.min(template.card_style(style_id).radius.max(10.0))
}

fn plan_video_card(
    node: &Node,
    frame: VideoFrame,
    markdown: &str,
    poster_dims: Option<(u32, u32)>,
    template: &Template,
    lang: Lang,
) -> CardPlan {
    let style = template.card_style(&node.style);
    let m = &template.image_metrics;
    let tm = &template.text_metrics;
    let is_seamless = matches!(frame, VideoFrame::Seamless);

    let (pad_x, top_y, _, _, _) = frame.geometry(m.padding, style.radius, m.image_radius, false);
    let inner_w = (node.w - pad_x * 2.0).max(20.0);

    // Seamless mode renders zero caption area; Card & Window support optional Markdown captions below.
    let (raw_md_ops, md_h, raw_md_links) = if is_seamless || markdown.trim().is_empty() {
        (Vec::new(), 0.0, Vec::new())
    } else {
        let meta_x = pad_x + 6.0;
        let meta_w = (inner_w - 12.0).max(20.0);
        let md_metrics = MarkdownRenderMetrics {
            x: meta_x,
            start_y: 0.0,
            inner_w: meta_w,
            align: TextAlign::Left,
            tag_size: tm.tag_size,
            title_size: m.caption_size,
            title_weight: FontWeight::SEMIBOLD,
            title_line_height: 1.35,
            body_size: m.sub_size,
            body_line_height: 1.4,
            list_line_height: 1.4,
            block_gap: 5.0,
            list_item_gap: 4.0,
            list_number_size: 12.5,
            list_number_width: 16.0,
            list_number_gap: 6.0,
            tag_color: hsla_to_rgba(style.tag),
            title_color: hsla_to_rgba(style.text),
            body_color: hsla_to_rgba(style.body),
            link_color: hsla_to_rgba(style.link),
            num_color: hsla_to_rgba(if style.id.as_str() == StyleId::ACCENT_ID {
                style.text.opacity(0.85)
            } else {
                style.tag
            }),
            code_tone: InlineCodeTone::from_style(style),
        };
        layout_markdown_blocks(markdown, &md_metrics, template)
    };
    let has_caption = md_h > 0.0;
    let (_, _, bottom_pad, raw_outer_radius, raw_media_radius) =
        frame.geometry(m.padding, style.radius, m.image_radius, has_caption);
    let (outer_radius, media_radius) = if is_seamless {
        let r = seamless_video_corner_radius(template, &node.style);
        (r, r)
    } else {
        (raw_outer_radius, raw_media_radius)
    };
    let meta_total_h = if has_caption {
        m.block_gap + md_h + 4.0
    } else {
        0.0
    };

    let natural_video_h = match poster_dims {
        Some((iw, ih)) if iw > 0 && ih > 0 => (inner_w * (ih as f32 / iw as f32)).clamp(120.0, 960.0),
        _ => (inner_w * 9.0 / 16.0).clamp(160.0, 420.0),
    };
    let content_h = (top_y + natural_video_h + meta_total_h + bottom_pad).ceil();
    let world_h = content_h.max(node.min_h).ceil();
    let video_h = (world_h - top_y - bottom_pad - meta_total_h).max(natural_video_h);

    let mut content_ops = Vec::new();
    let mut y = top_y;

    // Minimal macOS 3-dot window header bar for `VideoFrame::Window`.
    if frame == VideoFrame::Window {
        let divider = hsla_to_rgba(style.border.unwrap_or_else(|| style.text.opacity(0.14)));
        content_ops.push(DrawOp::HLine {
            x1: 0.0,
            x2: node.w,
            y: VideoFrame::WINDOW_HEADER_H,
            color: divider,
            width: 1.0,
        });
        let dot_y = (VideoFrame::WINDOW_HEADER_H - 9.0) * 0.5;
        for (idx, dot_rgba) in [
            [0.98, 0.37, 0.34, 0.85],
            [0.99, 0.74, 0.18, 0.85],
            [0.16, 0.78, 0.25, 0.85],
        ]
        .into_iter()
        .enumerate()
        {
            content_ops.push(DrawOp::RoundedRect {
                x: 12.0 + idx as f32 * 14.0,
                y: dot_y,
                w: 9.0,
                h: 9.0,
                radius: 4.5,
                fill: Some(dot_rgba),
                stroke: None,
            });
        }
    }

    // Empty video placeholder (subtle dashed rounded box inviting click/drop `.mp4/.mov`).
    if poster_dims.is_none() {
        let default_style = template.card_style(&StyleId::default_slot());
        let stroke_col = hsla_to_rgba(default_style.tag.opacity(0.48));
        let fill_col = hsla_to_rgba(if is_seamless {
            m.placeholder_bg.opacity(0.55)
        } else {
            m.placeholder_bg
        });
        content_ops.push(DrawOp::DashedRoundedRect {
            x: pad_x,
            y,
            w: inner_w,
            h: video_h,
            radius: media_radius,
            fill: Some(fill_col),
            stroke: (stroke_col, 1.5),
            dash: [7.0, 5.0],
        });

        // Centered subtle play emblem + hint label.
        let cx = pad_x + inner_w * 0.5;
        let cy = y + video_h * 0.5 - 14.0;
        let badge_r = 20.0_f32;
        content_ops.push(DrawOp::RoundedRect {
            x: cx - badge_r,
            y: cy - badge_r,
            w: badge_r * 2.0,
            h: badge_r * 2.0,
            radius: badge_r,
            fill: Some(hsla_to_rgba(default_style.tag.opacity(0.14))),
            stroke: None,
        });
        content_ops.push(DrawOp::Polygon {
            points: vec![
                (cx - 5.0, cy - 8.5),
                (cx + 9.5, cy),
                (cx - 5.0, cy + 8.5),
            ],
            fill: hsla_to_rgba(default_style.tag.opacity(0.85)),
        });

        let placeholder = lang.inline_video_placeholder();
        let label_color = hsla_to_rgba(default_style.tag);
        let label_lh = 13.0 * 1.35;
        let (lw, _) = measure_text_block(&TextRasterSpec {
            text: placeholder,
            mono: false,
            font_size: 13.0,
            font_weight: FontWeight::MEDIUM.0,
            line_height: label_lh,
            color: label_color,
            max_width: None,
            spans: &[],
            scale: STANDARD_RASTER_SCALE,
        });
        content_ops.push(DrawOp::Text {
            x: pad_x + (inner_w - lw) * 0.5,
            y: cy + badge_r + 12.0,
            max_width: None,
            clip_width: None,
            align: DrawTextAlign::Left,
            text: placeholder.into(),
            mono: false,
            font_size: 13.0,
            font_weight: FontWeight::MEDIUM.0,
            line_height: label_lh,
            color: label_color,
            spans: Vec::new(),
        });
    }

    let image_slot = Some((Rect::new(pad_x, y, inner_w, video_h), media_radius));
    y += video_h;

    let mut links = Vec::new();
    if md_h > 0.0 {
        let md_y = y + m.block_gap;
        for op in raw_md_ops {
            content_ops.push(offset_draw_op(&op, 0.0, md_y));
        }
        for (rect, url) in raw_md_links {
            links.push((Rect::new(rect.x, rect.y + md_y, rect.w, rect.h), url));
        }
    }

    // Seamless mode emits ZERO outer card background/border.
    let mut ops = Vec::with_capacity(content_ops.len() + 1);
    if !is_seamless {
        let outer_stroke = match frame {
            VideoFrame::Card => style.border.map(|b| (hsla_to_rgba(b), 1.0)),
            VideoFrame::Window => Some((
                hsla_to_rgba(style.border.unwrap_or_else(|| style.text.opacity(0.14))),
                1.0,
            )),
            VideoFrame::Seamless => None,
        };
        ops.push(DrawOp::RoundedRect {
            x: 0.0,
            y: 0.0,
            w: node.w,
            h: world_h,
            radius: outer_radius,
            fill: Some(hsla_to_rgba(style.bg)),
            stroke: outer_stroke,
        });
    }
    ops.extend(content_ops);

    CardPlan {
        world_w: node.w,
        world_h,
        content_h,
        // Video cards always render crisp upright GPU textures without per-frame CoreGraphics rebakes.
        rotation: 0.0,
        corner_radius: outer_radius,
        suppress_box_chrome: is_seamless,
        image_slot,
        links,
        ops,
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
        // Outer dark shell (subtle border in Dark mode so the shell separates cleanly from the canvas)
        DrawOp::RoundedRect {
            x: 0.0,
            y: 0.0,
            w: node.w,
            h: world_h,
            radius: ct.outer_radius,
            fill: Some(hsla_to_rgba(ct.outer_bg)),
            stroke: template
                .mode
                .is_dark()
                .then(|| (hsla_to_rgba(ct.header_divider), 1.0)),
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
            align: DrawTextAlign::Left,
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
            align: DrawTextAlign::Left,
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
            align: DrawTextAlign::Right(node.w - ct.header_pad_x),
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

    for (line_idx, raw_line) in raw_lines.iter().enumerate() {
        let row_y = box_y + ct.code_pad_y + line_idx as f32 * (line_h + line_gap);
        if line_numbers {
            base_ops.push(DrawOp::Text {
                x: row_x,
                y: row_y,
                max_width: None,
                clip_width: None,
                align: DrawTextAlign::Right((ct.line_number_width - 10.0).max(4.0)),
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
                        border: None,
                        font_scale: None,
                        bold: false,
                        italic: false,
                        strikethrough: false,
                        underline: false,
                    })
                    .collect()
            })
            .unwrap_or_default();

        base_ops.push(DrawOp::Text {
            x: row_x + code_x_off,
            y: row_y,
            max_width: None,
            clip_width: Some(code_clip_w),
            align: DrawTextAlign::Left,
            text: (*raw_line).to_string(),
            mono: true,
            font_size: ct.font_size,
            font_weight: FontWeight::NORMAL.0,
            line_height: line_h,
            color: default_code_color,
            spans,
        });
    }

    CardPlan {
        world_w: node.w,
        world_h,
        content_h,
        rotation: node.rotation,
        corner_radius: ct.outer_radius,
        suppress_box_chrome: false,
        image_slot: None,
        links: Vec::new(),
        ops: base_ops,
    }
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
        DrawOp::Polyline {
            points,
            color,
            width,
        } => DrawOp::Polyline {
            points: points.iter().map(|(x, y)| (x + dx, y + dy)).collect(),
            color: *color,
            width: *width,
        },
        DrawOp::Polygon { points, fill } => DrawOp::Polygon {
            points: points.iter().map(|(x, y)| (x + dx, y + dy)).collect(),
            fill: *fill,
        },
        DrawOp::Image {
            x,
            y,
            w,
            h,
            radius,
            image,
        } => DrawOp::Image {
            x: x + dx,
            y: y + dy,
            w: *w,
            h: *h,
            radius: *radius,
            image: image.clone(),
        },
        DrawOp::DashedRoundedRect {
            x,
            y,
            w,
            h,
            radius,
            fill,
            stroke,
            dash,
        } => DrawOp::DashedRoundedRect {
            x: x + dx,
            y: y + dy,
            w: *w,
            h: *h,
            radius: *radius,
            fill: *fill,
            stroke: *stroke,
            dash: *dash,
        },
        DrawOp::Ellipse {
            cx,
            cy,
            rx,
            ry,
            stroke_color,
            stroke_width,
        } => DrawOp::Ellipse {
            cx: cx + dx,
            cy: cy + dy,
            rx: *rx,
            ry: *ry,
            stroke_color: *stroke_color,
            stroke_width: *stroke_width,
        },
        DrawOp::EncodedImage {
            x,
            y,
            w,
            h,
            radius,
            bytes,
        } => DrawOp::EncodedImage {
            x: x + dx,
            y: y + dy,
            w: *w,
            h: *h,
            radius: *radius,
            bytes: bytes.clone(),
        },
        DrawOp::SubSurface {
            cx,
            cy,
            w,
            h,
            scale,
            rotation_deg,
            shadow,
            ops,
        } => DrawOp::SubSurface {
            cx: cx + dx,
            cy: cy + dy,
            w: *w,
            h: *h,
            scale: *scale,
            rotation_deg: *rotation_deg,
            shadow: *shadow,
            ops: ops.clone(),
        },
        DrawOp::Text {
            x,
            y,
            max_width,
            clip_width,
            align,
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
            align: *align,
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
    base_color: [f32; 4],
    link_color: [f32; 4],
    tone: InlineCodeTone,
    template: &Template,
) -> (String, Vec<TextSpanStyle>, Vec<(std::ops::Range<usize>, String)>) {
    let parsed = parse_inline_markup(input);
    let (code_bg_hsla, code_fg_hsla) = match tone {
        InlineCodeTone::Accent => (gpui::black().opacity(0.18), gpui::white()),
        InlineCodeTone::Dark => {
            if template.mode.is_dark() {
                (template.inline_code_bg, template.inline_code_fg)
            } else {
                let dark = Template::resolve(template.id, crate::model::ThemeMode::Dark);
                (gpui::white().opacity(0.12), dark.inline_code_fg)
            }
        }
        InlineCodeTone::Light => {
            if !template.mode.is_dark() {
                (template.inline_code_bg, template.inline_code_fg)
            } else {
                let light = Template::resolve(template.id, crate::model::ThemeMode::Light);
                (light.inline_code_bg, light.inline_code_fg)
            }
        }
    };
    let code_bg = hsla_to_rgba(code_bg_hsla);
    let code_fg = hsla_to_rgba(code_fg_hsla);
    let mark_bg: [f32; 4] = match tone {
        InlineCodeTone::Dark => [0.91, 0.65, 0.35, 0.28],
        InlineCodeTone::Accent => [1.0, 1.0, 1.0, 0.28],
        InlineCodeTone::Light => [0.97, 0.84, 0.46, 0.50],
    };
    let link_fg = link_color;
    let arrow_alpha = if tone == InlineCodeTone::Accent {
        0.80
    } else {
        0.68
    };
    let arrow_fg = [
        link_fg[0],
        link_fg[1],
        link_fg[2],
        link_fg[3] * arrow_alpha,
    ];
    let (pill_bg, pill_border) = match tone {
        InlineCodeTone::Accent => ([1.0, 1.0, 1.0, 0.16], [1.0, 1.0, 1.0, 0.30]),
        InlineCodeTone::Dark => (
            [link_fg[0], link_fg[1], link_fg[2], link_fg[3] * 0.13],
            [link_fg[0], link_fg[1], link_fg[2], link_fg[3] * 0.24],
        ),
        InlineCodeTone::Light => (
            [link_fg[0], link_fg[1], link_fg[2], link_fg[3] * 0.085],
            [link_fg[0], link_fg[1], link_fg[2], link_fg[3] * 0.18],
        ),
    };
    let strike_fg = [
        base_color[0],
        base_color[1],
        base_color[2],
        base_color[3] * 0.58,
    ];

    let mut out = String::with_capacity(parsed.text.len() + 32);
    let mut spans = Vec::with_capacity(parsed.spans.len() * 2);
    let mut links = Vec::new();
    let mut cursor = 0usize;

    for span in parsed.spans {
        if span.range.start < cursor
            || span.range.end > parsed.text.len()
            || span.range.start >= span.range.end
        {
            continue;
        }
        if span.range.start > cursor {
            out.push_str(&parsed.text[cursor..span.range.start]);
        }
        let seg = &parsed.text[span.range.clone()];

        match span.style {
            InlineStyle::Bold => {
                let start = out.len();
                out.push_str(seg);
                let end = out.len();
                spans.push(TextSpanStyle {
                    byte_range: start..end,
                    color: None,
                    background: None,
                    border: None,
                    font_scale: None,
                    bold: true,
                    italic: false,
                    strikethrough: false,
                    underline: false,
                });
            }
            InlineStyle::Italic => {
                let start = out.len();
                out.push_str(seg);
                let end = out.len();
                spans.push(TextSpanStyle {
                    byte_range: start..end,
                    color: None,
                    background: None,
                    border: None,
                    font_scale: None,
                    bold: false,
                    italic: true,
                    strikethrough: false,
                    underline: false,
                });
            }
            InlineStyle::Strikethrough => {
                let start = out.len();
                out.push_str(seg);
                let end = out.len();
                spans.push(TextSpanStyle {
                    byte_range: start..end,
                    color: Some(strike_fg),
                    background: None,
                    border: None,
                    font_scale: None,
                    bold: false,
                    italic: false,
                    strikethrough: true,
                    underline: false,
                });
            }
            InlineStyle::Highlight => {
                let start = out.len();
                out.push_str(seg);
                let end = out.len();
                spans.push(TextSpanStyle {
                    byte_range: start..end,
                    color: None,
                    background: Some(mark_bg),
                    border: None,
                    font_scale: None,
                    bold: false,
                    italic: false,
                    strikethrough: false,
                    underline: false,
                });
            }
            InlineStyle::Code => {
                let start = out.len();
                out.push_str(seg);
                let end = out.len();
                spans.push(TextSpanStyle {
                    byte_range: start..end,
                    color: Some(code_fg),
                    background: Some(code_bg),
                    border: None,
                    font_scale: None,
                    bold: false,
                    italic: false,
                    strikethrough: false,
                    underline: false,
                });
            }
            InlineStyle::Link => {
                let link_start = out.len();
                out.push_str(seg);
                let label_end = out.len();
                spans.push(TextSpanStyle {
                    byte_range: link_start..label_end,
                    color: Some(link_fg),
                    background: None,
                    border: None,
                    font_scale: None,
                    bold: false,
                    italic: false,
                    strikethrough: false,
                    underline: true,
                });
                if !seg.ends_with('↗') && !seg.ends_with('→') {
                    // Word joiner + hair space keep `↗` attached cleanly without underlining it.
                    out.push_str("\u{2060}\u{200A}");
                    let arrow_start = out.len();
                    out.push('↗');
                    let arrow_end = out.len();
                    spans.push(TextSpanStyle {
                        byte_range: arrow_start..arrow_end,
                        color: Some(arrow_fg),
                        background: None,
                        border: None,
                        font_scale: Some(0.76),
                        bold: false,
                        italic: false,
                        strikethrough: false,
                        underline: false,
                    });
                }
                let link_end = out.len();
                if let Some(url) = span.url {
                    links.push((link_start..link_end, url));
                }
            }
            InlineStyle::BareLink => {
                // Add subtle outer breathing room outside the pill span (never inside the span,
                // so CoreText can never orphan a whitespace sliver of the pill on line wrap).
                push_outer_pad_before_pill(&mut out);
                let pill_start = out.len();
                push_atomic_pill_label(&mut out, seg);
                out.push_str("\u{2060}\u{202F}\u{2060}");
                let arrow_start = out.len();
                out.push('↗');
                let arrow_end = out.len();
                let pill_end = out.len();

                spans.push(TextSpanStyle {
                    byte_range: pill_start..pill_end,
                    color: Some(link_fg),
                    background: Some(pill_bg),
                    border: Some(pill_border),
                    font_scale: Some(0.90),
                    bold: false,
                    italic: false,
                    strikethrough: false,
                    underline: false,
                });
                spans.push(TextSpanStyle {
                    byte_range: arrow_start..arrow_end,
                    color: Some(arrow_fg),
                    background: None,
                    border: None,
                    font_scale: Some(0.76),
                    bold: false,
                    italic: false,
                    strikethrough: false,
                    underline: false,
                });
                if let Some(url) = span.url {
                    links.push((pill_start..pill_end, url));
                }
                push_outer_pad_after_pill(&mut out, &parsed.text[span.range.end..]);
            }
        }
        cursor = span.range.end;
    }

    if cursor < parsed.text.len() {
        out.push_str(&parsed.text[cursor..]);
    }

    (out, spans, links)
}

fn push_atomic_pill_label(out: &mut String, label: &str) {
    for ch in label.chars() {
        out.push(ch);
        if matches!(ch, '/' | '.' | '-' | '_' | '@' | ':' | '(' | ')') {
            out.push('\u{2060}');
        }
    }
}

fn push_outer_pad_before_pill(out: &mut String) {
    let Some(prev) = out.chars().next_back() else {
        return;
    };
    if matches!(
        prev,
        '\n' | '：' | '，' | '。' | '；' | '、' | '（' | '「' | '『' | '【' | '《'
    ) {
        return;
    }
    if prev.is_whitespace() {
        out.push('\u{2009}');
    } else {
        out.push_str(" \u{2009}");
    }
}

fn push_outer_pad_after_pill(out: &mut String, rest: &str) {
    let Some(next) = rest.chars().next() else {
        return;
    };
    if matches!(
        next,
        '\n' | '，' | '。' | '；' | '！' | '？' | '、' | '）' | '」' | '』' | '】' | '》'
    ) {
        return;
    }
    if next.is_whitespace() {
        out.push('\u{2009}');
    } else {
        out.push_str("\u{2009} ");
    }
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
    if let Some(full) = card.full {
        let _ = window.drop_image(full.image);
    }
}

/// Hash a node's visual appearance (excluding `x, y` position) so dragging never rebakes textures.
fn hash_node_visual_content(
    node: &Node,
    template: &Template,
    image_dims: &HashMap<String, (u32, u32)>,
    lang: Lang,
) -> u64 {
    let mut h = DefaultHasher::new();
    template.id.hash(&mut h);
    template.mode.hash(&mut h);
    node.w.to_bits().hash(&mut h);
    node.min_h.to_bits().hash(&mut h);
    if !matches!(node.content, NodeContent::Video { .. }) {
        node.rotation.to_bits().hash(&mut h);
    }
    node.style.hash(&mut h);
    match &node.content {
        NodeContent::Text {
            size,
            surface,
            align,
            markdown,
        } => {
            0u8.hash(&mut h);
            size.hash(&mut h);
            surface.hash(&mut h);
            align.hash(&mut h);
            markdown.hash(&mut h);
        }
        NodeContent::Sticky { markdown } => {
            1u8.hash(&mut h);
            markdown.hash(&mut h);
        }
        NodeContent::Image {
            asset,
            frame,
            markdown,
            ..
        } => {
            2u8.hash(&mut h);
            asset.hash(&mut h);
            frame.hash(&mut h);
            let dims = asset
                .as_deref()
                .and_then(|k| image_dims.get(k).copied());
            dims.hash(&mut h);
            if dims.is_none() {
                lang.hash(&mut h);
            }
            markdown.hash(&mut h);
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
        NodeContent::Stat { label, value, note } => {
            4u8.hash(&mut h);
            label.hash(&mut h);
            value.hash(&mut h);
            note.hash(&mut h);
        }
        NodeContent::Bar { title, items } => {
            5u8.hash(&mut h);
            title.hash(&mut h);
            items.len().hash(&mut h);
            for item in items {
                item.label.hash(&mut h);
                item.value.to_bits().hash(&mut h);
                item.display.hash(&mut h);
            }
        }
        NodeContent::Stamp { text } => {
            6u8.hash(&mut h);
            text.hash(&mut h);
        }
        NodeContent::Video {
            asset,
            poster,
            frame,
            markdown,
            ..
        } => {
            7u8.hash(&mut h);
            asset.hash(&mut h);
            poster.hash(&mut h);
            frame.hash(&mut h);
            let dims = poster
                .as_deref()
                .and_then(|k| image_dims.get(k).copied());
            dims.hash(&mut h);
            if dims.is_none() {
                lang.hash(&mut h);
            }
            markdown.hash(&mut h);
        }
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::AssetStore;
    use crate::model::sample::{
        guide_board_for, guide_embedded_assets, sample_free_id, sample_node_id,
    };

    #[test]
    fn localized_guide_boards_have_no_overlapping_cards_and_fit_inside_frame() {
        let template = Template::beige();
        let highlights = HashMap::new();

        for lang in [Lang::Zh, Lang::En] {
            let board = guide_board_for(lang);
            let assets = AssetStore::from_embedded(guide_embedded_assets(lang));
            let image_dims = assets.image_dimensions();
            let mut cache = CardTextureCache::new();
            cache.set_lang(lang);
            let rects = cache.node_rects(&board, &template, &highlights, &image_dims);

            // 1. Verify zero card-to-card overlap with >= 24px gap.
            for (i, a) in board.nodes.iter().enumerate() {
                let ra = rects[&a.id];
                for b in &board.nodes[i + 1..] {
                    let rb = rects[&b.id];
                    let pad = 24.0;
                    let overlaps = ra.x < rb.right() + pad
                        && ra.right() + pad > rb.x
                        && ra.y < rb.bottom() + pad
                        && ra.bottom() + pad > rb.y;
                    assert!(
                        !overlaps,
                        "guide_board({lang:?}) cards {:?} ({ra:?}) and {:?} ({rb:?}) overlap or are too close",
                        a.id, b.id
                    );
                }
            }

            // 2. Verify workflow cards (2, 3, 4) fit comfortably inside frame 100, and
            // template/widget showcase cards (9, 10, 11, 12) fit comfortably inside frame 102.
            for (frame_idx, card_indices) in
                [(100u128, &[2u128, 3, 4][..]), (102u128, &[9u128, 10, 11, 12][..])]
            {
                let frame = board
                    .free(sample_free_id(frame_idx))
                    .expect("guide board must contain expected frame");
                let frame_right = frame.x + frame.w;
                let frame_bottom = frame.y + frame.h;
                for &idx in card_indices {
                    let r = rects[&sample_node_id(idx)];
                    assert!(
                        r.x >= frame.x + 20.0
                            && r.right() <= frame_right - 20.0
                            && r.y >= frame.y + 30.0
                            && r.bottom() <= frame_bottom - 20.0,
                        "guide_board({lang:?}) card {idx} ({r:?}) overflows frame {frame_idx} ({}, {}, {}, {})",
                        frame.x,
                        frame.y,
                        frame_right,
                        frame_bottom
                    );
                }
            }
        }
    }

    #[test]
    fn renders_bare_url_as_compact_pill_and_labeled_link_with_subtle_arrow() {
        let tpl = Template::beige();
        let lavender = tpl.card_style(&StyleId::lavender());
        let (plain, spans, links) = build_inline_spans(
            "演示教程：https://x.com/tellumaapp/status/1234567890123456789?s=20 与 [官网](https://telluma.app)",
            hsla_to_rgba(lavender.body),
            hsla_to_rgba(lavender.link),
            InlineCodeTone::from_style(lavender),
            &tpl,
        );

        assert!(plain.contains("x.\u{2060}com/\u{2060}tellumaapp"));
        assert!(!plain.contains("1234567890123456789"));
        assert!(plain.contains("官网\u{2060}\u{200A}↗"));
        assert_eq!(links.len(), 2);
        assert_eq!(
            links[0].1,
            "https://x.com/tellumaapp/status/1234567890123456789?s=20"
        );
        assert_eq!(links[1].1, "https://telluma.app");

        // Bare link uses a bordered pill without underline; labeled link uses underline + un-underlined arrow.
        let pill_span = spans
            .iter()
            .find(|s| s.border.is_some())
            .expect("bare link should produce a bordered pill span");
        assert!(!pill_span.underline);
        assert_eq!(pill_span.font_scale, Some(0.90));
        assert_eq!(pill_span.byte_range, links[0].0);

        let text_link_span = spans
            .iter()
            .find(|s| s.underline)
            .expect("labeled link should produce an underlined span");
        assert_eq!(&plain[text_link_span.byte_range.clone()], "官网");
    }

    #[test]
    fn headings_render_inline_code_highlight_and_clickable_links() {
        let tpl = Template::slate();
        let node = Node {
            id: NodeId::new(),
            x: 0.0,
            y: 0.0,
            w: 440.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Text {
                size: crate::model::TextSize::M,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: "# 使用 `@telluma` 快速上手\n## ==重点== 查看 [指南](https://telluma.app)"
                    .into(),
            },
        };
        let mut cache = CardTextureCache::new();
        let plan = cache.ensure_plan(&node, &tpl, &HashMap::new(), &HashMap::new());
        assert!(plan.world_h > 80.0);
        assert_eq!(plan.links.len(), 1);
        assert_eq!(plan.links[0].1, "https://telluma.app");

        let text_ops: Vec<(&str, &[TextSpanStyle])> = plan
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Text { text, spans, .. } => Some((text.as_str(), spans.as_slice())),
                _ => None,
            })
            .collect();
        assert_eq!(text_ops.len(), 2);
        assert_eq!(text_ops[0].0, "使用 @telluma 快速上手");
        assert_eq!(text_ops[0].1.len(), 1);
        assert!(text_ops[0].1[0].background.is_some());
        assert_eq!(&text_ops[0].0[text_ops[0].1[0].byte_range.clone()], "@telluma");
        assert!(text_ops[1].0.starts_with("重点 查看 指南"));
        assert!(text_ops[1].1.iter().any(|s| s.background.is_some()));
        assert!(text_ops[1].1.iter().any(|s| s.underline));
    }

    #[test]
    fn high_zoom_lru_evicts_oldest_cards_while_keeping_standard_cache() {
        let tpl = Template::beige();
        let highlights = HashMap::new();
        let image_dims = HashMap::new();
        let mut cache = CardTextureCache::new();

        let nodes: Vec<Node> = (0..(MAX_HIGH_ZOOM_CARDS + 3))
            .map(|i| Node {
                id: NodeId::new(),
                x: (i as f32) * 320.0,
                y: 0.0,
                w: 280.0,
                min_h: 0.0,
                rotation: 0.0,
                style: StyleId::default_slot(),
                group_id: None,
                content: NodeContent::Text {
                    size: crate::model::TextSize::M,
                    surface: CardSurface::Solid,
                    align: TextAlign::Left,
                    markdown: format!("Card {i}"),
                },
            })
            .collect();

        for node in &nodes {
            assert!(
                cache
                    .get_or_bake_card(node, RasterTier::Standard, &tpl, &highlights, &image_dims, None)
                    .is_some()
            );
            assert!(
                cache
                    .get_or_bake_card(node, RasterTier::HighZoom, &tpl, &highlights, &image_dims, None)
                    .is_some()
            );
        }

        // Re-touching the very first node promotes it to MRU so it survives eviction.
        let _ = cache.get_or_bake_card(
            &nodes[0],
            RasterTier::HighZoom,
            &tpl,
            &highlights,
            &image_dims,
            None,
        );
        let evicted = cache.take_excess_high_zoom();
        assert_eq!(evicted.len(), 3);
        assert_eq!(cache.high_zoom_count(), MAX_HIGH_ZOOM_CARDS);
        assert!(cache.has_card(nodes[0].id, RasterTier::HighZoom));
        assert!(!cache.has_card(nodes[1].id, RasterTier::HighZoom));
        assert!(!cache.has_card(nodes[2].id, RasterTier::HighZoom));
        assert!(!cache.has_card(nodes[3].id, RasterTier::HighZoom));
        // Standard (2x) textures remain cached for evicted nodes.
        assert!(cache.has_card(nodes[1].id, RasterTier::Standard));
    }

    #[test]
    fn background_high_zoom_job_inserts_fresh_and_rejects_stale_hash() {
        let tpl = Template::beige();
        let highlights = HashMap::new();
        let image_dims = HashMap::new();
        let mut cache = CardTextureCache::new();
        let node = Node {
            id: NodeId::new(),
            x: 0.0,
            y: 0.0,
            w: 320.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Text {
                size: crate::model::TextSize::M,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: "Async HighZoom card".into(),
            },
        };

        let job = cache
            .prepare_high_zoom_job(&node, &tpl, &highlights, &image_dims, None)
            .expect("job should be prepared");
        let hash = job.content_hash;
        let baked = job.execute().expect("background rasterization should succeed");

        assert!(cache.insert_high_zoom_if_fresh(node.id, hash, baked.clone()));
        assert!(cache.get_cached_card(node.id, RasterTier::HighZoom).is_some());
        // Stale hash (e.g. after content edit or theme change) must be discarded cleanly.
        assert!(!cache.insert_high_zoom_if_fresh(node.id, hash.wrapping_add(1), baked));
    }

    #[test]
    fn video_card_plans_seamless_card_and_window_frames_cleanly() {
        let tpl = Template::beige();
        let highlights = HashMap::new();
        let mut image_dims = HashMap::new();
        image_dims.insert("assets/poster.png".to_string(), (1920, 1080));

        // 1. Populated Seamless video: zero card bg/border ops, suppress_box_chrome=true, no caption.
        let seamless_node = Node {
            id: NodeId::new(),
            x: 0.0,
            y: 0.0,
            w: 560.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Video {
                asset: Some("assets/demo.mp4".into()),
                poster: Some("assets/poster.png".into()),
                duration_ms: 6_000,
                frame: VideoFrame::Seamless,
                playback: crate::model::VideoPlayback::Hold,
                speed: crate::model::VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: true,
                markdown: "# Hidden caption in seamless mode".into(),
            },
        };
        let mut cache = CardTextureCache::new();
        let p_seamless = cache.ensure_plan(&seamless_node, &tpl, &highlights, &image_dims);
        assert!(p_seamless.suppress_box_chrome);
        assert!(p_seamless.ops.is_empty());
        assert_eq!(p_seamless.world_w, 560.0);
        assert_eq!(p_seamless.world_h, 315.0);
        let (slot, slot_r) = p_seamless.image_slot.expect("seamless media slot");
        assert_eq!(slot, Rect::new(0.0, 0.0, 560.0, 315.0));
        assert!((10.0..=12.0).contains(&slot_r));

        // 2. Empty Seamless video: renders subtle dashed placeholder box.
        let empty_seamless = Node {
            id: NodeId::new(),
            content: NodeContent::Video {
                asset: None,
                poster: None,
                duration_ms: 0,
                frame: VideoFrame::Seamless,
                playback: crate::model::VideoPlayback::Hold,
                speed: crate::model::VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: true,
                markdown: String::new(),
            },
            ..seamless_node.clone()
        };
        let p_empty = cache.ensure_plan(&empty_seamless, &tpl, &highlights, &image_dims);
        assert!(p_empty.suppress_box_chrome);
        assert!(p_empty
            .ops
            .iter()
            .any(|op| matches!(op, DrawOp::DashedRoundedRect { .. })));

        // 3. Card frame: renders card surface + Markdown caption below.
        let card_node = Node {
            id: NodeId::new(),
            content: NodeContent::Video {
                asset: Some("assets/demo.mp4".into()),
                poster: Some("assets/poster.png".into()),
                duration_ms: 6_000,
                frame: VideoFrame::Card,
                playback: crate::model::VideoPlayback::Loop,
                speed: crate::model::VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: false,
                markdown: "# 演示说明".into(),
            },
            ..seamless_node.clone()
        };
        let p_card = cache.ensure_plan(&card_node, &tpl, &highlights, &image_dims);
        assert!(!p_card.suppress_box_chrome);
        assert!(p_card.world_h > 340.0);
        assert!(p_card.ops.iter().any(|op| matches!(op, DrawOp::RoundedRect { .. })));
        assert!(p_card.ops.iter().any(|op| matches!(op, DrawOp::Text { .. })));

        // 4. Window frame: renders 3-dot traffic light header bar + divider + caption.
        let win_node = Node {
            id: NodeId::new(),
            content: NodeContent::Video {
                asset: Some("assets/demo.mp4".into()),
                poster: Some("assets/poster.png".into()),
                duration_ms: 6_000,
                frame: VideoFrame::Window,
                playback: crate::model::VideoPlayback::Hold,
                speed: crate::model::VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: true,
                markdown: "# 录屏窗口".into(),
            },
            ..seamless_node
        };
        let p_win = cache.ensure_plan(&win_node, &tpl, &highlights, &image_dims);
        assert!(!p_win.suppress_box_chrome);
        assert!(p_win.ops.iter().any(|op| matches!(op, DrawOp::HLine { y, .. } if (*y - VideoFrame::WINDOW_HEADER_H).abs() < 0.01)));

        // 5. Playback/mute/duration/rotation changes must NOT invalidate video card visual cache hash.
        let mut toggled = win_node.clone();
        toggled.rotation = 3.0;
        if let NodeContent::Video {
            playback,
            speed,
            trim_start_ms,
            trim_end_ms,
            muted,
            duration_ms,
            ..
        } = &mut toggled.content
        {
            *playback = crate::model::VideoPlayback::Loop;
            *speed = crate::model::VideoSpeed::X1_5;
            *trim_start_ms = 500;
            *trim_end_ms = 4_000;
            *muted = false;
            *duration_ms = 9_500;
        }
        assert_eq!(
            hash_node_visual_content(&win_node, &tpl, &image_dims, Lang::Zh),
            hash_node_visual_content(&toggled, &tpl, &image_dims, Lang::Zh),
            "toggling playback/muted/duration_ms/rotation must not trigger video card rebakes"
        );
        let p_toggled = cache.ensure_plan(&toggled, &tpl, &highlights, &image_dims);
        assert_eq!(p_toggled.rotation, 0.0, "video cards always render upright");
    }
}
