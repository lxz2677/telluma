//! Canvas template definitions: dynamic card palettes, code theme, typography metrics,
//! and animation timing tokens (`docs/ui-and-templates.md`, `docs/play-mode.md`).

use gpui::{Hsla, Rgba};

use crate::engine::{CodeTokenKind, CubicBezier};
use crate::model::{CardSurface, StyleId, TemplateId, TextSize, ThemeMode};

use super::{hex, hex_alpha};

/// One named card style entry in a template's dynamic palette.
///
/// Shared by `Text`, `Sticky`, and `Image` cards so templates can define any number of swatches.
#[derive(Debug, Clone, PartialEq)]
pub struct CardStyleDef {
    /// Stable identifier stored on `Node::style` (e.g. `"default"`, `"soft"`, `"accent"`).
    pub id: StyleId,
    /// User-facing swatch label.
    pub name: &'static str,
    pub bg: Hsla,
    pub border: Option<Hsla>,
    /// Primary title / heading color.
    pub text: Hsla,
    /// Small top tag color.
    pub tag: Hsla,
    /// Body text, list text, and subtitle color.
    pub body: Hsla,
    /// Inline Markdown link foreground color harmonized with this card's own hue.
    pub link: Hsla,
    /// Play-mode focus highlight ring color matched to this card's own hue.
    pub focus_ring: Hsla,
    /// Corner radius in world px.
    pub radius: f32,
}

/// Resolved paint colors for a text card combining its palette slot (`StyleId`) and [`CardSurface`].
#[derive(Debug, Clone, Copy)]
pub struct ResolvedSurfaceStyle {
    pub bg: Option<Hsla>,
    pub border: Option<(Hsla, f32)>,
    pub text: Hsla,
    pub tag: Hsla,
    pub body: Hsla,
    pub link: Hsla,
    pub list_marker: Hsla,
    pub radius: f32,
    pub is_dark_surface: bool,
    pub is_accent_solid: bool,
    /// Suppress play-mode box shadow & focus ring (used by [`CardSurface::Plain`] and [`CardSurface::Callout`]).
    pub suppress_box_chrome: bool,
}

/// Visual definition for one grouping-frame semantic color slot in a [`Template`].
///
/// Always rendered as a subtle, airy background container so cards inside remain the focal point.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameStyleDef {
    /// Stable slot identifier stored on `FreeContent::Frame::style` (`"default"`, `"sage"`, `"sky"`, `"rose"`, `"lavender"`).
    pub id: StyleId,
    /// User-facing swatch label.
    pub name: &'static str,
    /// Toolbar swatch dot fill color (opaque tint representative of this frame style).
    pub swatch: Hsla,
    /// Subtle translucent background fill painted inside the frame.
    pub fill: Hsla,
    /// Dashed frame outline stroke color.
    pub border: Hsla,
    /// Title pill text color.
    pub label_text: Hsla,
    /// Title pill outline border color.
    pub pill_border: Hsla,
}

/// Syntax highlight palette for code blocks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CodeColors {
    pub default: Hsla,
    pub keyword: Hsla,
    pub string: Hsla,
    pub function: Hsla,
    pub comment: Hsla,
    pub property: Hsla,
    pub number: Hsla,
    pub punctuation: Hsla,
    pub shell_prompt: Hsla,
    pub shell_status: Hsla,
}

impl CodeColors {
    /// Resolve a [`CodeTokenKind`] to its template highlight color.
    pub const fn color_for(&self, kind: CodeTokenKind) -> Hsla {
        match kind {
            CodeTokenKind::Keyword => self.keyword,
            CodeTokenKind::String => self.string,
            CodeTokenKind::Function => self.function,
            CodeTokenKind::Comment => self.comment,
            CodeTokenKind::Property => self.property,
            CodeTokenKind::Number => self.number,
            CodeTokenKind::Punctuation => self.punctuation,
            CodeTokenKind::ShellPrompt => self.shell_prompt,
            CodeTokenKind::ShellStatus => self.shell_status,
        }
    }
}

/// Dedicated visual theme and layout metrics for `Code` cards.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CodeTheme {
    pub outer_bg: Hsla,
    pub outer_radius: f32,
    pub header_height: f32,
    pub header_pad_x: f32,
    pub header_divider: Hsla,
    pub title_color: Hsla,
    pub title_size: f32,
    pub file_color: Hsla,
    pub file_size: f32,
    pub lang_color: Hsla,
    pub lang_size: f32,
    pub code_bg: Hsla,
    pub code_radius: f32,
    pub code_margin: f32,
    pub code_pad_y: f32,
    pub code_pad_x: f32,
    pub font_size: f32,
    pub line_height_ratio: f32,
    pub line_number_width: f32,
    pub line_number_color: Hsla,
    pub focus_ring: Hsla,
    pub colors: CodeColors,
}

/// Per-size typography metrics for `Text` cards (`S` / `M` / `L`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextPresetMetrics {
    pub title_size: f32,
    pub title_letter_spacing: f32,
    pub body_size: f32,
    pub padding: f32,
}

/// Typography and spacing metrics for `Text` cards (world px).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextMetrics {
    pub small: TextPresetMetrics,
    pub medium: TextPresetMetrics,
    pub large: TextPresetMetrics,
    pub title_line_height: f32,
    pub body_line_height: f32,
    pub list_line_height: f32,
    pub list_item_gap: f32,
    pub list_number_size: f32,
    pub list_number_width: f32,
    pub list_number_gap: f32,
    pub tag_size: f32,
    pub tag_letter_spacing: f32,
    pub block_gap: f32,
}

impl TextMetrics {
    pub const fn preset(&self, size: TextSize) -> TextPresetMetrics {
        match size {
            TextSize::S => self.small,
            TextSize::M => self.medium,
            TextSize::L => self.large,
        }
    }
}

/// Layout metrics for `Sticky` cards (world px).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StickyMetrics {
    pub title_size: f32,
    pub title_line_height: f32,
    pub padding: f32,
    pub block_gap: f32,
}

/// Layout metrics and placeholder styling for `Image` cards (world px).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageMetrics {
    pub padding: f32,
    pub image_height: f32,
    pub image_radius: f32,
    pub placeholder_bg: Hsla,
    pub caption_size: f32,
    pub sub_size: f32,
    pub block_gap: f32,
}

/// System font family names (no bundled font files in v1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontStack {
    /// UI and card text font family.
    pub sans: &'static str,
    /// Code blocks, HUD page counter, and zoom percentage.
    pub mono: &'static str,
}

/// Template-driven visual tokens for the play-mode top chapter progress bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProgressBarTheme {
    /// Background track color of unplayed chapter segments.
    pub track: Hsla,
    /// Fill color of the currently active chapter segment and indicator dot.
    pub fill_active: Hsla,
    /// Fill color of completed chapter segments.
    pub fill_done: Hsla,
    /// Understated text color of the active chapter label.
    pub text: Hsla,
}

/// Animation durations, delays, and easing curves (seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionTokens {
    /// Play-mode camera flight duration (1000ms).
    pub camera_play_secs: f64,
    /// Edit-mode camera animation duration (fit/zoom/exit play: 600ms).
    pub camera_edit_secs: f64,
    pub camera_easing: CubicBezier,

    /// Intra-step stagger between simultaneous nodes (140ms).
    pub step_stagger_secs: f64,

    pub node_fade_secs: f64,
    pub node_fade_delay_secs: f64,
    pub node_scale_secs: f64,
    pub node_scale_delay_secs: f64,
    pub node_scale_from: f32,

    pub edge_draw_secs: f64,
    pub edge_draw_delay_secs: f64,
    pub edge_arrow_fade_secs: f64,
    pub edge_arrow_delay_secs: f64,
    pub edge_label_fade_secs: f64,
    pub edge_label_delay_secs: f64,

    pub free_fade_secs: f64,
    pub free_fade_delay_secs: f64,

    pub item_fade_secs: f64,
    pub item_slide_secs: f64,
    pub item_delay_secs: f64,
    pub item_slide_offset_px: f32,

    pub hud_fade_secs: f64,
    pub hud_initial_show_secs: f64,
    pub f_hold_threshold_secs: f64,
    pub highlight_fade_secs: f64,
    pub ghost_fade_delay_secs: f64,
    pub ghost_fade_secs: f64,
    pub ghost_hide_secs: f64,

    pub ease: CubicBezier,
    pub spring_out: CubicBezier,
    pub edge_draw_easing: CubicBezier,
}

impl Default for MotionTokens {
    fn default() -> Self {
        Self {
            camera_play_secs: 1.25,
            camera_edit_secs: 0.65,
            camera_easing: CubicBezier::CAMERA,
            step_stagger_secs: 0.0,
            node_fade_secs: 0.50,
            node_fade_delay_secs: 0.58,
            node_scale_secs: 0.60,
            node_scale_delay_secs: 0.58,
            node_scale_from: 0.94,
            edge_draw_secs: 0.72,
            edge_draw_delay_secs: 0.22,
            edge_arrow_fade_secs: 0.22,
            edge_arrow_delay_secs: 0.84,
            edge_label_fade_secs: 0.32,
            edge_label_delay_secs: 0.68,
            free_fade_secs: 0.48,
            free_fade_delay_secs: 0.46,
            item_fade_secs: 0.38,
            item_slide_secs: 0.44,
            item_delay_secs: 0.06,
            item_slide_offset_px: 8.0,
            hud_fade_secs: 0.30,
            hud_initial_show_secs: 0.0,
            f_hold_threshold_secs: 0.45,
            highlight_fade_secs: 0.40,
            ghost_fade_delay_secs: 0.20,
            ghost_fade_secs: 0.38,
            ghost_hide_secs: 0.24,
            ease: CubicBezier::EASE,
            spring_out: CubicBezier::SPRING_OUT,
            edge_draw_easing: CubicBezier::EDGE_DRAW,
        }
    }
}

/// Complete visual template for rendering a board's canvas content.
#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    pub id: TemplateId,
    /// Active light/dark variant of this template (identical layout metrics across both modes).
    pub mode: ThemeMode,
    pub name: &'static str,

    // Canvas & grid.
    pub canvas_bg: Hsla,
    pub dot_color: Hsla,

    // Dynamic card style palette (Text, Sticky, Image).
    pub card_styles: Vec<CardStyleDef>,
    pub default_text_style: StyleId,
    pub default_sticky_style: StyleId,
    pub default_image_style: StyleId,

    // Dedicated code-card theme.
    pub code_theme: CodeTheme,

    // Card typography & layout metrics.
    pub text_metrics: TextMetrics,
    pub sticky_metrics: StickyMetrics,
    pub image_metrics: ImageMetrics,

    // Edges & highlights.
    pub edge: Hsla,
    pub edge_pending: Hsla,
    pub highlight: Hsla,
    pub ghost_outline: Hsla,
    pub label_border: Hsla,
    pub card_shadow: Hsla,

    // Free elements.
    pub free_label_text: Hsla,
    pub free_label_size: f32,
    pub frame_styles: Vec<FrameStyleDef>,
    pub frame_border: Hsla,
    pub frame_fill: Hsla,
    pub frame_radius: f32,
    pub frame_label_text: Hsla,
    pub shape_stroke: Hsla,
    pub shape_stroke_width: f32,

    // Inline text accents.
    pub list_number: Hsla,
    pub inline_code_fg: Hsla,
    pub inline_code_bg: Hsla,

    // Signature overlay colors tuned for this template's background.
    pub signature_icon_bg: Hsla,
    pub signature_icon_fg: Hsla,
    pub signature_text: Hsla,
    pub signature_text_2: Hsla,

    // Play-mode top chapter progress bar colors tuned for this template's background.
    pub progress_bar: ProgressBarTheme,

    pub fonts: FontStack,
    pub motion: MotionTokens,
}

impl Template {
    /// Load the light variant of the template matching `id`.
    pub fn for_id(id: TemplateId) -> Self {
        Self::resolve(id, ThemeMode::Light)
    }

    /// Resolve a template in the requested light or dark [`ThemeMode`].
    ///
    /// Both variants share 100% identical typography, padding, and corner-radius metrics so
    /// switching between Light and Dark never shifts card heights or edge routes.
    pub fn resolve(id: TemplateId, mode: ThemeMode) -> Self {
        match (id, mode) {
            (TemplateId::Beige, ThemeMode::Light) => Self::beige(),
            (TemplateId::Beige, ThemeMode::Dark) => Self::beige_dark(),
            (TemplateId::Slate, ThemeMode::Light) => Self::slate(),
            (TemplateId::Slate, ThemeMode::Dark) => Self::slate_dark(),
            (TemplateId::Editorial, ThemeMode::Light) => Self::editorial(),
            (TemplateId::Editorial, ThemeMode::Dark) => Self::editorial_dark(),
        }
    }

    /// Representative dual-tone `(primary_surface, accent)` pair for compact template swatch dots.
    pub fn swatch_pair(id: TemplateId) -> (Hsla, Hsla) {
        match id {
            TemplateId::Beige => (hex(0xf3ede0), hex(0xb85c3f)),
            TemplateId::Slate => (hex(0xeef2f7), hex(0x2563eb)),
            TemplateId::Editorial => (hex(0x111113), hex(0xc83226)),
        }
    }

    /// Resolve a card style ID against this template's dynamic palette,
    /// falling back to the first entry if the ID does not exist in this template.
    pub fn card_style(&self, id: &StyleId) -> &CardStyleDef {
        self.card_styles
            .iter()
            .find(|s| s.id == *id)
            .unwrap_or(&self.card_styles[0])
    }

    /// Resolve a grouping-frame style ID against this template's 5-slot frame palette,
    /// falling back to the default frame style if the ID is empty or unknown.
    pub fn frame_style(&self, id: &StyleId) -> &FrameStyleDef {
        self.frame_styles
            .iter()
            .find(|s| s.id == *id)
            .unwrap_or(&self.frame_styles[0])
    }

    /// Resolve the play-mode focus ring color matched to `node`'s own card palette.
    pub fn node_focus_ring(&self, node: &crate::model::Node) -> Hsla {
        match &node.content {
            crate::model::NodeContent::Code { .. } => self.code_theme.focus_ring,
            _ => self.card_style(&node.style).focus_ring,
        }
    }

    /// Resolve exact surface fill, border, and canvas-readable ink colors for a text card.
    pub fn resolve_text_surface(
        &self,
        style_id: &StyleId,
        surface: CardSurface,
    ) -> ResolvedSurfaceStyle {
        let style = self.card_style(style_id);
        let base = self.card_style(&StyleId::default_slot());
        let is_dark_canvas = self.mode.is_dark();
        let id = style.id.as_str();
        let is_neutral = matches!(id, StyleId::DEFAULT_ID | StyleId::SOFT_ID);
        let is_dark_slot = id == StyleId::DARK_ID;
        let is_accent_slot = id == StyleId::ACCENT_ID;

        match surface {
            CardSurface::Solid => {
                let list_marker = if is_accent_slot {
                    style.text.opacity(0.85)
                } else {
                    style.tag
                };
                ResolvedSurfaceStyle {
                    bg: Some(style.bg),
                    border: style.border.map(|b| (b, 1.0)),
                    text: style.text,
                    tag: style.tag,
                    body: style.body,
                    link: style.link,
                    list_marker,
                    radius: style.radius,
                    is_dark_surface: style.bg.l < 0.45,
                    is_accent_solid: is_accent_slot,
                    suppress_box_chrome: false,
                }
            }
            CardSurface::Outline => {
                let stroke = if is_neutral {
                    base.text.opacity(if is_dark_canvas { 0.24 } else { 0.22 })
                } else if is_dark_slot {
                    base.text.opacity(0.65)
                } else {
                    style.focus_ring.opacity(if is_dark_canvas { 0.72 } else { 0.65 })
                };
                let tag = if is_neutral || is_dark_slot {
                    base.tag
                } else if is_accent_slot {
                    style.focus_ring
                } else {
                    style.tag
                };
                let link = if is_neutral || is_dark_slot {
                    base.link
                } else if is_accent_slot {
                    style.focus_ring
                } else {
                    style.link
                };
                ResolvedSurfaceStyle {
                    bg: None,
                    border: Some((stroke, 1.5)),
                    text: base.text,
                    tag,
                    body: base.body,
                    link,
                    list_marker: tag,
                    radius: style.radius,
                    is_dark_surface: is_dark_canvas,
                    is_accent_solid: false,
                    suppress_box_chrome: false,
                }
            }
            CardSurface::Plain => {
                let (text, tag, link) = if is_accent_slot {
                    (style.focus_ring, style.focus_ring.opacity(0.82), style.focus_ring)
                } else if is_neutral || is_dark_slot {
                    (base.text, base.tag, base.link)
                } else {
                    (base.text, style.tag, style.link)
                };
                ResolvedSurfaceStyle {
                    bg: None,
                    border: None,
                    text,
                    tag,
                    body: base.body,
                    link,
                    list_marker: tag,
                    radius: style.radius.min(8.0),
                    is_dark_surface: is_dark_canvas,
                    is_accent_solid: false,
                    suppress_box_chrome: true,
                }
            }
            CardSurface::Callout => {
                let tint = if is_neutral {
                    self.highlight
                } else if is_dark_slot {
                    base.text.opacity(0.82)
                } else {
                    style.focus_ring
                };
                let tint_alpha = if is_dark_canvas { 0.14 } else { 0.085 };
                let bg = blend_over_opaque(tint, self.canvas_bg, tint_alpha);
                let link = if is_neutral || is_dark_slot {
                    base.link
                } else if is_accent_slot {
                    style.focus_ring
                } else {
                    style.link
                };
                ResolvedSurfaceStyle {
                    bg: Some(bg),
                    border: None,
                    text: base.text,
                    tag: tint,
                    body: base.body,
                    link,
                    list_marker: tint,
                    radius: style.radius.min(10.0),
                    is_dark_surface: is_dark_canvas,
                    is_accent_solid: false,
                    suppress_box_chrome: true,
                }
            }
        }
    }

    /// First-edition "Beige" (米黄 · 浅色) template matching `docs/ui-and-templates.md`.
    pub fn beige() -> Self {
        let card_styles = vec![
            CardStyleDef {
                id: StyleId::default_slot(),
                name: "白底",
                bg: hex(0xffffff),
                border: Some(hex(0xe6dfd8)),
                text: hex(0x141413),
                tag: hex(0x6c6a64),
                body: hex(0x3d3d3a),
                link: hex(0x9c523a),
                focus_ring: hex(0x7d7a72),
                radius: 12.0,
            },
            CardStyleDef {
                id: StyleId::soft(),
                name: "米色",
                bg: hex(0xefe9de),
                border: None,
                text: hex(0x141413),
                tag: hex(0x6c6a64),
                body: hex(0x3d3d3a),
                link: hex(0x9c523a),
                focus_ring: hex(0x9c9282),
                radius: 16.0,
            },
            CardStyleDef {
                id: StyleId::dark(),
                name: "深色",
                bg: hex(0x181715),
                border: None,
                text: hex(0xfaf9f5),
                tag: hex(0xa09d96),
                body: hex(0xd9d6cf),
                link: hex(0x9bc4e2),
                focus_ring: hex(0x4a4843),
                radius: 16.0,
            },
            CardStyleDef {
                id: StyleId::accent(),
                name: "强调",
                bg: hex(0xb85c3f),
                border: None,
                text: hex(0xffffff),
                tag: hex_alpha(0xffffff, 0.76),
                body: hex_alpha(0xffffff, 0.92),
                link: hex(0xffffff),
                focus_ring: hex(0xb85c3f),
                radius: 16.0,
            },
            CardStyleDef {
                id: StyleId::sticky(),
                name: "便签",
                bg: hex(0xf6e6c6),
                border: None,
                text: hex(0x141413),
                tag: hex(0x6b5a3a),
                body: hex(0x141413),
                link: hex(0x7c5522),
                focus_ring: hex(0xc49a52),
                radius: 6.0,
            },
            CardStyleDef {
                id: StyleId::sage(),
                name: "绿",
                bg: hex(0xe3ece3),
                border: None,
                text: hex(0x141413),
                tag: hex(0x4f6b52),
                body: hex(0x2c3a2e),
                link: hex(0x36613c),
                focus_ring: hex(0x6a946f),
                radius: 16.0,
            },
            CardStyleDef {
                id: StyleId::sky(),
                name: "蓝",
                bg: hex(0xe3ebf2),
                border: None,
                text: hex(0x141413),
                tag: hex(0x4a647a),
                body: hex(0x2b3844),
                link: hex(0x2f5a80),
                focus_ring: hex(0x648bb0),
                radius: 16.0,
            },
            CardStyleDef {
                id: StyleId::rose(),
                name: "红",
                bg: hex(0xf4e4e1),
                border: None,
                text: hex(0x141413),
                tag: hex(0x8a4b44),
                body: hex(0x442b29),
                link: hex(0x8c433c),
                focus_ring: hex(0xc2766e),
                radius: 16.0,
            },
            CardStyleDef {
                id: StyleId::lavender(),
                name: "紫",
                bg: hex(0xece6f3),
                border: None,
                text: hex(0x141413),
                tag: hex(0x63557a),
                body: hex(0x362f42),
                link: hex(0x5a4580),
                focus_ring: hex(0x8a77b0),
                radius: 16.0,
            },
        ];

        Self {
            id: TemplateId::Beige,
            mode: ThemeMode::Light,
            name: "米黄",
            canvas_bg: hex(0xfaf9f5),
            dot_color: hex_alpha(0x141413, 0.18),
            card_styles,
            default_text_style: StyleId::default_slot(),
            default_sticky_style: StyleId::sticky(),
            default_image_style: StyleId::default_slot(),
            code_theme: CodeTheme {
                outer_bg: hex(0x181715),
                outer_radius: 12.0,
                header_height: 46.0,
                header_pad_x: 18.0,
                header_divider: hex(0x2c2a26),
                title_color: hex(0xfaf9f5),
                title_size: 14.0,
                file_color: hex(0xa09d96),
                file_size: 13.0,
                lang_color: hex(0x8e8b82),
                lang_size: 12.0,
                code_bg: hex(0x1f1e1b),
                code_radius: 8.0,
                code_margin: 14.0,
                code_pad_y: 16.0,
                code_pad_x: 20.0,
                font_size: 16.0,
                line_height_ratio: 1.7,
                line_number_width: 28.0,
                line_number_color: hex(0x8e8b82),
                focus_ring: hex(0x5a5751),
                colors: CodeColors {
                    default: hex(0xfaf9f5),
                    keyword: hex(0xe8a55a),
                    string: hex(0x5db8a6),
                    function: hex(0xe8b4a0),
                    comment: hex(0x8e8b82),
                    property: hex(0x9bc4e2),
                    number: hex(0xe08e79),
                    punctuation: hex(0x9a968e),
                    shell_prompt: hex(0x5db8a6),
                    shell_status: hex(0xe8a55a),
                },
            },
            text_metrics: TextMetrics {
                small: TextPresetMetrics {
                    title_size: 24.0,
                    title_letter_spacing: -0.5,
                    body_size: 15.0,
                    padding: 28.0,
                },
                medium: TextPresetMetrics {
                    title_size: 32.0,
                    title_letter_spacing: -0.5,
                    body_size: 18.0,
                    padding: 32.0,
                },
                large: TextPresetMetrics {
                    title_size: 52.0,
                    title_letter_spacing: -1.0,
                    body_size: 20.0,
                    padding: 40.0,
                },
                title_line_height: 1.18,
                body_line_height: 1.55,
                list_line_height: 1.5,
                list_item_gap: 10.0,
                list_number_size: 14.0,
                list_number_width: 14.0,
                list_number_gap: 12.0,
                tag_size: 13.0,
                tag_letter_spacing: 1.5,
                block_gap: 14.0,
            },
            sticky_metrics: StickyMetrics {
                title_size: 26.0,
                title_line_height: 1.4,
                padding: 28.0,
                block_gap: 12.0,
            },
            image_metrics: ImageMetrics {
                padding: 14.0,
                image_height: 236.0,
                image_radius: 8.0,
                placeholder_bg: hex(0xe8e0d2),
                caption_size: 18.0,
                sub_size: 14.0,
                block_gap: 10.0,
            },
            edge: hex(0xcc785c),
            edge_pending: hex(0xd4cabb),
            highlight: hex(0xcc785c),
            ghost_outline: hex(0x6c6a64),
            label_border: hex(0xe6dfd8),
            card_shadow: hex_alpha(0x141413, 0.10),
            free_label_text: hex(0x3d3d3a),
            free_label_size: 34.0,
            frame_styles: vec![
                FrameStyleDef {
                    id: StyleId::default_slot(),
                    name: "暖米",
                    swatch: hex(0xe9e1d2),
                    fill: hex_alpha(0xefe9de, 0.35),
                    border: hex(0xc9bfae),
                    label_text: hex(0x3d3d3a),
                    pill_border: hex(0xe6dfd8),
                },
                FrameStyleDef {
                    id: StyleId::sage(),
                    name: "绿",
                    swatch: hex(0xd6e5d7),
                    fill: hex_alpha(0xdbe8dc, 0.36),
                    border: hex(0xa8bfa9),
                    label_text: hex(0x3b533e),
                    pill_border: hex(0xcad9cb),
                },
                FrameStyleDef {
                    id: StyleId::sky(),
                    name: "蓝",
                    swatch: hex(0xd4e2ee),
                    fill: hex_alpha(0xdbe6f0, 0.36),
                    border: hex(0xa5b9cc),
                    label_text: hex(0x364d61),
                    pill_border: hex(0xc8d7e4),
                },
                FrameStyleDef {
                    id: StyleId::rose(),
                    name: "红",
                    swatch: hex(0xeed7d2),
                    fill: hex_alpha(0xf2deda, 0.36),
                    border: hex(0xd2aba5),
                    label_text: hex(0x6e3a34),
                    pill_border: hex(0xe4cbc6),
                },
                FrameStyleDef {
                    id: StyleId::lavender(),
                    name: "紫",
                    swatch: hex(0xe2d8ee),
                    fill: hex_alpha(0xe7dff1, 0.36),
                    border: hex(0xb8accb),
                    label_text: hex(0x4d4061),
                    pill_border: hex(0xd5cbe3),
                },
            ],
            frame_border: hex(0xc9bfae),
            frame_fill: hex_alpha(0xefe9de, 0.35),
            frame_radius: 28.0,
            frame_label_text: hex(0x3d3d3a),
            shape_stroke: hex(0xcc785c),
            shape_stroke_width: 3.0,
            list_number: hex(0xa9583e),
            inline_code_fg: hex(0xa9583e),
            inline_code_bg: hex_alpha(0x141413, 0.06),
            signature_icon_bg: hex(0x141413),
            signature_icon_fg: hex(0xfaf9f5),
            signature_text: hex(0x141413),
            signature_text_2: hex(0x6c6a64),
            progress_bar: ProgressBarTheme {
                track: hex_alpha(0x141413, 0.09),
                fill_active: hex_alpha(0xcc785c, 0.92),
                fill_done: hex_alpha(0xcc785c, 0.40),
                text: hex(0x6c6a64),
            },
            fonts: FontStack {
                sans: ".SystemUIFont",
                // CoreText exposes Menlo publicly on all macOS versions; "SF Mono" is hidden
                // by macOS unless manually installed and would otherwise fall back to sans-serif.
                mono: "Menlo",
            },
            motion: MotionTokens::default(),
        }
    }

    /// Warm charcoal dark companion to the "Beige" (米黄 · 深色) template.
    ///
    /// Preserves 100% identical typography, spacing, radii, and 9-slot palette IDs so toggling
    /// Light ↔ Dark produces zero layout drift. The `"dark"` high-contrast slot naturally inverts
    /// to a crisp warm-paper light card so contrast callouts remain unmistakable on a dark canvas.
    pub fn beige_dark() -> Self {
        let base = Self::beige();
        let card_styles = vec![
            CardStyleDef {
                id: StyleId::default_slot(),
                name: "白底",
                bg: hex(0x22211e),
                border: Some(hex(0x36342f)),
                text: hex(0xf5f3ee),
                tag: hex(0x9e9a90),
                body: hex(0xd4d0c7),
                link: hex(0xe09c7e),
                focus_ring: hex(0x8e8a80),
                radius: 12.0,
            },
            CardStyleDef {
                id: StyleId::soft(),
                name: "米色",
                bg: hex(0x2b2722),
                border: Some(hex(0x3c3730)),
                text: hex(0xf5f3ee),
                tag: hex(0xa7a093),
                body: hex(0xd6d1c6),
                link: hex(0xe09c7e),
                focus_ring: hex(0x9e9585),
                radius: 16.0,
            },
            CardStyleDef {
                id: StyleId::dark(),
                name: "深色",
                bg: hex(0xede8de),
                border: None,
                text: hex(0x141413),
                tag: hex(0x6c6a64),
                body: hex(0x3d3d3a),
                link: hex(0x9c523a),
                focus_ring: hex(0xb8b2a6),
                radius: 16.0,
            },
            CardStyleDef {
                id: StyleId::accent(),
                name: "强调",
                bg: hex(0xb85c3f),
                border: None,
                text: hex(0xffffff),
                tag: hex_alpha(0xffffff, 0.76),
                body: hex_alpha(0xffffff, 0.92),
                link: hex(0xffffff),
                focus_ring: hex(0xd47a5d),
                radius: 16.0,
            },
            CardStyleDef {
                id: StyleId::sticky(),
                name: "便签",
                bg: hex(0x3b321f),
                border: Some(hex(0x52462b)),
                text: hex(0xf7e7c4),
                tag: hex(0xc7ae7e),
                body: hex(0xeee0c2),
                link: hex(0xe8c682),
                focus_ring: hex(0xc9a55c),
                radius: 6.0,
            },
            CardStyleDef {
                id: StyleId::sage(),
                name: "绿",
                bg: hex(0x1f2c23),
                border: Some(hex(0x314437)),
                text: hex(0xe4f0e6),
                tag: hex(0x90b597),
                body: hex(0xc4d8c8),
                link: hex(0x94cfa0),
                focus_ring: hex(0x7fa886),
                radius: 16.0,
            },
            CardStyleDef {
                id: StyleId::sky(),
                name: "蓝",
                bg: hex(0x1e2934),
                border: Some(hex(0x304050)),
                text: hex(0xe3edf7),
                tag: hex(0x8ab0ce),
                body: hex(0xc0d3e4),
                link: hex(0x96c6ec),
                focus_ring: hex(0x7ca6cc),
                radius: 16.0,
            },
            CardStyleDef {
                id: StyleId::rose(),
                name: "红",
                bg: hex(0x342222),
                border: Some(hex(0x4c3333)),
                text: hex(0xf7e5e3),
                tag: hex(0xd18f88),
                body: hex(0xe2c4c0),
                link: hex(0xe6a49d),
                focus_ring: hex(0xcf867e),
                radius: 16.0,
            },
            CardStyleDef {
                id: StyleId::lavender(),
                name: "紫",
                bg: hex(0x282234),
                border: Some(hex(0x3d344e)),
                text: hex(0xefe9f8),
                tag: hex(0xac9bcc),
                body: hex(0xd1c7e3),
                link: hex(0xc2aee6),
                focus_ring: hex(0xa692cc),
                radius: 16.0,
            },
        ];

        Self {
            id: TemplateId::Beige,
            mode: ThemeMode::Dark,
            name: base.name,
            canvas_bg: hex(0x171614),
            dot_color: hex_alpha(0xfaf9f5, 0.14),
            card_styles,
            default_text_style: base.default_text_style,
            default_sticky_style: base.default_sticky_style,
            default_image_style: base.default_image_style,
            code_theme: CodeTheme {
                outer_bg: hex(0x1f1e1b),
                header_divider: hex(0x33312c),
                code_bg: hex(0x131210),
                focus_ring: hex(0x8a867c),
                ..base.code_theme
            },
            text_metrics: base.text_metrics,
            sticky_metrics: base.sticky_metrics,
            image_metrics: ImageMetrics {
                placeholder_bg: hex(0x2b2924),
                ..base.image_metrics
            },
            edge: hex(0xd98468),
            edge_pending: hex(0x49453e),
            highlight: hex(0xd98468),
            ghost_outline: hex(0x8e8a81),
            label_border: hex(0x3a3731),
            card_shadow: hex_alpha(0x000000, 0.36),
            free_label_text: hex(0xdcd8cf),
            free_label_size: base.free_label_size,
            frame_styles: vec![
                FrameStyleDef {
                    id: StyleId::default_slot(),
                    name: "暖米",
                    swatch: hex(0x4a453d),
                    fill: hex_alpha(0x2d2a25, 0.42),
                    border: hex(0x534e46),
                    label_text: hex(0xd6d2c9),
                    pill_border: hex(0x3a3731),
                },
                FrameStyleDef {
                    id: StyleId::sage(),
                    name: "绿",
                    swatch: hex(0x2e4636),
                    fill: hex_alpha(0x1d2b22, 0.44),
                    border: hex(0x3f5a47),
                    label_text: hex(0xb9d4be),
                    pill_border: hex(0x2f4335),
                },
                FrameStyleDef {
                    id: StyleId::sky(),
                    name: "蓝",
                    swatch: hex(0x2c4154),
                    fill: hex_alpha(0x1c2834, 0.44),
                    border: hex(0x3d556c),
                    label_text: hex(0xb7cee3),
                    pill_border: hex(0x2d3f50),
                },
                FrameStyleDef {
                    id: StyleId::rose(),
                    name: "红",
                    swatch: hex(0x523433),
                    fill: hex_alpha(0x312020, 0.44),
                    border: hex(0x664442),
                    label_text: hex(0xe2bdb9),
                    pill_border: hex(0x4a3130),
                },
                FrameStyleDef {
                    id: StyleId::lavender(),
                    name: "紫",
                    swatch: hex(0x403654),
                    fill: hex_alpha(0x262033, 0.44),
                    border: hex(0x52466a),
                    label_text: hex(0xcfc4e3),
                    pill_border: hex(0x3c334e),
                },
            ],
            frame_border: hex(0x534e46),
            frame_fill: hex_alpha(0x2d2a25, 0.42),
            frame_radius: base.frame_radius,
            frame_label_text: hex(0xd6d2c9),
            shape_stroke: hex(0xd98468),
            shape_stroke_width: base.shape_stroke_width,
            list_number: hex(0xe08e72),
            inline_code_fg: hex(0xe89d82),
            inline_code_bg: hex_alpha(0xfaf9f5, 0.10),
            signature_icon_bg: hex(0xf5f3ee),
            signature_icon_fg: hex(0x171614),
            signature_text: hex(0xf5f3ee),
            signature_text_2: hex(0x9e9a90),
            progress_bar: ProgressBarTheme {
                track: hex_alpha(0xfaf9f5, 0.12),
                fill_active: hex_alpha(0xd98468, 0.94),
                fill_done: hex_alpha(0xd98468, 0.44),
                text: hex(0x9b968d),
            },
            fonts: base.fonts,
            motion: base.motion,
        }
    }
}

/// Blend `fg` at `alpha` over opaque `bg` in sRGB space, returning a 100% opaque (`a = 1.0`) [`Hsla`].
fn blend_over_opaque(fg: Hsla, bg: Hsla, alpha: f32) -> Hsla {
    let a = (fg.a * alpha).clamp(0.0, 1.0);
    let fg_rgb: Rgba = fg.into();
    let bg_rgb: Rgba = bg.into();
    Hsla::from(Rgba {
        r: fg_rgb.r * a + bg_rgb.r * (1.0 - a),
        g: fg_rgb.g * a + bg_rgb.g * (1.0 - a),
        b: fg_rgb.b * a + bg_rgb.b * (1.0 - a),
        a: 1.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beige_template_resolves_known_and_unknown_style_ids() {
        let tpl = Template::for_id(TemplateId::Beige);
        assert_eq!(tpl.card_styles.len(), 9);
        assert_eq!(tpl.card_style(&StyleId::accent()).bg, hex(0xb85c3f));
        assert!(tpl.card_style(&StyleId::accent()).body.l > 0.95);
        assert!(tpl.card_style(&StyleId::accent()).tag.l > 0.95);
        assert_eq!(tpl.card_style(&StyleId::sticky()).radius, 6.0);
        assert_eq!(tpl.card_style(&StyleId::sage()).bg, hex(0xe3ece3));
        assert_eq!(tpl.card_style(&StyleId::sky()).bg, hex(0xe3ebf2));
        assert_eq!(tpl.card_style(&StyleId::rose()).bg, hex(0xf4e4e1));
        assert_eq!(tpl.card_style(&StyleId::lavender()).bg, hex(0xece6f3));

        // Unknown style IDs safely fall back to the template's primary default style.
        let fallback = tpl.card_style(&StyleId::new("future_neon_green"));
        assert_eq!(fallback.id, StyleId::default_slot());

        // 5-slot frame palette resolves all semantic hues and falls back safely.
        assert_eq!(tpl.frame_styles.len(), 5);
        assert_eq!(tpl.frame_style(&StyleId::sage()).border, hex(0xa8bfa9));
        assert_eq!(tpl.frame_style(&StyleId::sky()).border, hex(0xa5b9cc));
        assert_eq!(tpl.frame_style(&StyleId::rose()).border, hex(0xd2aba5));
        assert_eq!(tpl.frame_style(&StyleId::lavender()).border, hex(0xb8accb));
        assert_eq!(
            tpl.frame_style(&StyleId::new("unknown_frame")).id,
            StyleId::default_slot()
        );
    }

    #[test]
    fn code_colors_map_all_token_kinds() {
        let tpl = Template::beige();
        assert_eq!(
            tpl.code_theme.colors.color_for(CodeTokenKind::Keyword),
            hex(0xe8a55a)
        );
        assert_eq!(
            tpl.code_theme.colors.color_for(CodeTokenKind::String),
            hex(0x5db8a6)
        );
        assert_eq!(
            tpl.code_theme.colors.color_for(CodeTokenKind::ShellPrompt),
            hex(0x5db8a6)
        );
        assert_eq!(
            tpl.code_theme.colors.color_for(CodeTokenKind::ShellStatus),
            hex(0xe8a55a)
        );
    }

    #[test]
    fn beige_dark_preserves_exact_metrics_and_slot_ids() {
        let light = Template::resolve(TemplateId::Beige, ThemeMode::Light);
        let dark = Template::resolve(TemplateId::Beige, ThemeMode::Dark);

        assert_eq!(light.mode, ThemeMode::Light);
        assert_eq!(dark.mode, ThemeMode::Dark);
        assert!(light.canvas_bg.l > 0.9);
        assert!(dark.canvas_bg.l < 0.15);
        assert_eq!(light.text_metrics, dark.text_metrics);
        assert_eq!(light.sticky_metrics, dark.sticky_metrics);
        assert_eq!(light.card_styles.len(), dark.card_styles.len());
        for (l, d) in light.card_styles.iter().zip(dark.card_styles.iter()) {
            assert_eq!(l.id, d.id);
            assert_eq!(l.radius, d.radius);
        }
        assert_eq!(light.frame_styles.len(), dark.frame_styles.len());
        for (l, d) in light.frame_styles.iter().zip(dark.frame_styles.iter()) {
            assert_eq!(l.id, d.id);
        }
        // Contrast slot (`dark`) inverts to a warm light paper card in Dark mode.
        assert!(dark.card_style(&StyleId::dark()).bg.l > 0.85);
        assert!(dark.card_style(&StyleId::default_slot()).bg.l < 0.20);
    }

    #[test]
    fn all_templates_are_isomorphic_across_light_and_dark_modes() {
        let baseline = Template::beige();
        for id in TemplateId::ALL {
            let light = Template::resolve(id, ThemeMode::Light);
            let dark = Template::resolve(id, ThemeMode::Dark);
            assert_eq!(light.id, id);
            assert_eq!(dark.id, id);
            assert!(light.canvas_bg.l > 0.90);
            assert!(dark.canvas_bg.l < 0.15);

            // Identical typography & spacing metrics ensure zero layout drift on hot switch.
            assert_eq!(light.text_metrics, baseline.text_metrics);
            assert_eq!(dark.text_metrics, baseline.text_metrics);
            assert_eq!(light.sticky_metrics, baseline.sticky_metrics);
            assert_eq!(dark.sticky_metrics, baseline.sticky_metrics);
            assert_eq!(light.card_styles.len(), 9);
            assert_eq!(dark.card_styles.len(), 9);
            assert_eq!(light.frame_styles.len(), 5);
            assert_eq!(dark.frame_styles.len(), 5);
            for (l, (d, b)) in light
                .card_styles
                .iter()
                .zip(dark.card_styles.iter().zip(baseline.card_styles.iter()))
            {
                assert_eq!(l.id, b.id);
                assert_eq!(d.id, b.id);
                assert_eq!(l.radius, d.radius);
            }
            for (l, (d, b)) in light
                .frame_styles
                .iter()
                .zip(dark.frame_styles.iter().zip(baseline.frame_styles.iter()))
            {
                assert_eq!(l.id, b.id);
                assert_eq!(d.id, b.id);
            }
            assert!(dark.card_style(&StyleId::dark()).bg.l > 0.80);
            assert!(dark.card_style(&StyleId::default_slot()).bg.l < 0.20);
        }
    }

    #[test]
    fn callout_surface_is_opaque_and_suppresses_box_chrome_across_all_templates() {
        for id in TemplateId::ALL {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                let tpl = Template::resolve(id, mode);
                let canvas_rgb: Rgba = tpl.canvas_bg.into();
                for style in &tpl.card_styles {
                    let surf = tpl.resolve_text_surface(&style.id, CardSurface::Callout);
                    let bg = surf
                        .bg
                        .expect("Callout surface must resolve a solid background");
                    assert!(
                        bg.a >= 0.999,
                        "Callout bg must be opaque (a >= 0.999) for {:?}/{:?}/{:?}, got a={}",
                        id,
                        mode,
                        style.id,
                        bg.a
                    );
                    assert!(
                        surf.suppress_box_chrome,
                        "Callout must suppress play-mode box chrome for {:?}/{:?}/{:?}",
                        id,
                        mode,
                        style.id
                    );
                    // Blended color should actually tint canvas_bg rather than collapsing to it.
                    let bg_rgb: Rgba = bg.into();
                    let diff = (bg_rgb.r - canvas_rgb.r).abs()
                        + (bg_rgb.g - canvas_rgb.g).abs()
                        + (bg_rgb.b - canvas_rgb.b).abs();
                    assert!(
                        diff > 0.01,
                        "Callout bg should visibly tint canvas_bg for {:?}/{:?}/{:?}",
                        id,
                        mode,
                        style.id
                    );
                }
            }
        }
    }
}
