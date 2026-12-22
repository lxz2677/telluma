//! 单文件离线播放模式 HTML 导出引擎（纯逻辑，零 GPUI 依赖）。
//!
//! 职责：
//! 1. 直接复用 `model/markdown.rs` 与 `engine/highlight.rs` 在导出期预渲染所有卡片排版与代码语法高亮；
//! 2. 将 `.telluma` 内嵌图片与可选自定义署名图标 Base64 内联、内置平台矢量图标 SVG 内联；
//! 3. 生成单个 100% 离线自包含 `.html` 文件，内置与 `camera.rs`、`geometry.rs`、`player.rs`、
//!    `play_anim.rs` 同公式的轻量原生 JS 播放引擎，视觉与动效 1:1 对齐 Telluma 桌面端播放模式。

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use uuid::Uuid;

use crate::i18n::Lang;
use crate::model::{
    BarItem, Board, CodeLang, Corner, FreeContent, MarkdownBlock, Node, NodeContent, ShapeKind,
    Side, SignatureLayout, SignaturePlatform, SignatureSettings, StyleId, TableColAlign,
    TemplateId, TextSize, ThemeMode, VideoFrame, VideoPlayback, VideoSpeed, normalize_video_trim,
    parse_card_markdown, stat_value_font_size,
};

use super::camera::SignatureMetrics;
use super::highlight::{CodeTokenKind, InlineStyle, highlight_code_lines, parse_inline_markup};
use super::presenter::step_display_title;
use super::storage::{AssetStore, encode_base64, sniff_image_dimensions};

/// HTML 导出配置项。
#[derive(Debug, Clone)]
pub struct HtmlExportOptions {
    /// 浏览器标签页 `<title>`（通常取当前画布显示名）。
    pub title: String,
    /// 是否将当前画布署名快照内联进导出的 HTML。
    pub include_signature: bool,
    /// 本机全局署名设置（仅在 `include_signature == true` 时读取）。
    pub signature: Option<SignatureSettings>,
    /// 可选预知图片原始尺寸（`asset_path -> (w, h)`）；缺省时自动嗅探常见图片头信息。
    pub image_dims: HashMap<String, (u32, u32)>,
    /// 底部 HUD 进度高亮强调色（CSS hex，默认 `#007AFF`）。
    pub accent_css: String,
    /// 导出页面内置极简提示与 `<html lang>` 的界面语言（默认随应用当前语言）。
    pub lang: Lang,
    /// 可选初始固定主题；默认 `None` 表示按浏览者系统深/浅色（或嵌入宿主网页主题）自动适配，且随时可点 HUD 切换。
    pub theme_mode: Option<ThemeMode>,
    /// 是否将画布中的演讲讲稿内联进 HTML 供离线浏览器 `#presenter` 双屏演讲者视图使用（默认 `false` 保护隐私）。
    pub include_notes: bool,
}

impl Default for HtmlExportOptions {
    fn default() -> Self {
        Self {
            title: Lang::Zh.html_default_title().to_string(),
            include_signature: true,
            signature: None,
            image_dims: HashMap::new(),
            accent_css: "#007AFF".to_string(),
            lang: Lang::Zh,
            theme_mode: None,
            include_notes: false,
        }
    }
}

/// 生成默认建议导出文件名（`<画布名>.html`）。
pub fn suggested_html_filename(display_title: &str) -> String {
    suggested_html_filename_for(display_title, Lang::Zh)
}

/// 生成按当前语言本地化的默认建议导出文件名（`<画布名>.html`）。
pub fn suggested_html_filename_for(display_title: &str, lang: Lang) -> String {
    let clean = display_title.trim();
    let stem = if clean.is_empty() {
        lang.untitled_board_name()
    } else {
        clean
    };
    format!("{stem}.html")
}

/// 确保目标路径带有 `.html` 扩展名（保留 `.htm`）。
pub fn ensure_html_extension(path: &Path) -> PathBuf {
    let is_html = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"));
    if is_html {
        path.to_path_buf()
    } else {
        let mut os = path.as_os_str().to_os_string();
        os.push(".html");
        PathBuf::from(os)
    }
}

/// 将 [`Board`] 原子写入为单个离线播放模式 `.html` 文件。
pub fn write_board_html(
    path: &Path,
    board: &Board,
    assets: &AssetStore,
    options: &HtmlExportOptions,
) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let html = export_board_to_html(board, assets, options);
    let tmp = path.with_extension(format!("html.{}.tmp", Uuid::new_v4()));
    fs::write(&tmp, html.as_bytes())?;
    #[cfg(windows)]
    {
        if path.exists() {
            let _ = fs::remove_file(path);
        }
    }
    fs::rename(&tmp, path)
}

/// 将 [`Board`] 与内嵌资源渲染为完整的单文件离线播放模式 HTML 字符串。
pub fn export_board_to_html(
    board: &Board,
    assets: &AssetStore,
    options: &HtmlExportOptions,
) -> String {
    let template_id = board.template;

    let lang = options.lang;
    let title = if options.title.trim().is_empty() {
        lang.html_default_title()
    } else {
        options.title.trim()
    };
    let accent_css = sanitize_css_color(&options.accent_css);

    let payload = build_export_payload(board, assets, options);
    let json_raw = serde_json::to_string(&payload).expect("export payload must serialize");
    let json_safe = escape_json_for_script_tag(&json_raw);

    let signature_html = build_signature_html(board, options);
    let chapter_progress_html = build_chapter_progress_html(&payload.chapters, payload.show_progress);

    let mut out = String::with_capacity(json_safe.len() + 44_000);
    let theme_attr = match options.theme_mode {
        Some(ThemeMode::Dark) => " data-theme=\"dark\"",
        Some(ThemeMode::Light) => " data-theme=\"light\"",
        None => "",
    };
    let tpl_attr = format!(" data-template=\"{}\"", template_id.as_str());
    let _ = write!(
        out,
        "<!DOCTYPE html>\n<html lang=\"{}\"{tpl_attr}{theme_attr}>\n<head>\n<meta charset=\"UTF-8\">\n",
        lang.html_lang()
    );
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0, maximum-scale=1.0, user-scalable=no, viewport-fit=cover\">\n");
    out.push_str("<meta name=\"generator\" content=\"Telluma\">\n");
    out.push_str("<meta name=\"color-scheme\" content=\"light dark\">\n");
    let _ = writeln!(out, "<title>{}</title>", escape_html(title));
    out.push_str("<style>\n");
    out.push_str(&format!(":root {{ --ui-accent: {accent_css}; }}\n"));
    out.push_str(PLAYER_CSS);
    out.push_str("\n</style>\n");
    // 首屏渲染前同步探测 URL `?theme=` / 同源宿主网页 / 系统 `prefers-color-scheme`，彻底消除白屏闪烁
    if options.theme_mode.is_none() {
        out.push_str(THEME_BOOT_SCRIPT);
    }
    out.push_str("</head>\n<body>\n");
    out.push_str(
        "<div id=\"stage\">\n  \
           <div id=\"dot-grid\"></div>\n  \
           <div id=\"world\">\n    \
             <div id=\"frames-layer\"></div>\n    \
             <svg id=\"edges-svg\" xmlns=\"http://www.w3.org/2000/svg\"></svg>\n    \
             <div id=\"edge-labels-layer\"></div>\n    \
             <div id=\"nodes-layer\"></div>\n    \
             <div id=\"fg-frees-layer\"></div>\n  \
           </div>\n",
    );
    if !chapter_progress_html.is_empty() {
        out.push_str(&chapter_progress_html);
        out.push('\n');
    }
    if !signature_html.is_empty() {
        out.push_str(&signature_html);
        out.push('\n');
    }
    let has_videos = board
        .nodes
        .iter()
        .any(|n| matches!(n.content, NodeContent::Video { .. }));
    out.push_str(&build_hud_html(
        lang,
        !payload.chapters.is_empty(),
        payload.has_notes,
        has_videos,
    ));
    out.push_str("</div>\n<script>\nwindow.__TELLUMA_DATA__ = ");
    out.push_str(&json_safe);
    out.push_str(";\n");
    out.push_str(PLAYER_JS);
    out.push_str("\n</script>\n</body>\n</html>\n");
    out
}

// =============================================================================
// 导出数据载荷构建（纯 Rust 预渲染 Markdown & Tree-sitter 语法高亮）
// =============================================================================

#[derive(Serialize)]
struct ExportPayload {
    title: String,
    default_theme: &'static str,
    nodes: Vec<ExportNode>,
    edges: Vec<ExportEdge>,
    frees: Vec<ExportFree>,
    steps: Vec<Vec<String>>,
    step_titles: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    step_notes: Vec<String>,
    has_notes: bool,
    chapters: Vec<ExportChapter>,
    show_progress: bool,
    presenter_ui: ExportPresenterUi,
}

#[derive(Serialize)]
struct ExportPresenterUi {
    title: &'static str,
    current: &'static str,
    up_next: &'static str,
    notes: &'static str,
    empty_note: &'static str,
    ending_overview: &'static str,
    end_of_deck: &'static str,
    overview: &'static str,
    standalone_hint: &'static str,
    prev: &'static str,
    next: &'static str,
    theme: &'static str,
}

#[derive(Serialize)]
struct ExportChapter {
    title: String,
    start_step: usize,
    end_step: usize,
    step_count: usize,
}

#[derive(Serialize)]
struct ExportNode {
    id: String,
    x: f32,
    y: f32,
    w: f32,
    min_h: f32,
    rotation: f32,
    radius: f32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    no_ring: bool,
    group_id: Option<String>,
    kind: &'static str,
    style: String,
    html: String,
}

#[derive(Serialize)]
struct ExportEdge {
    id: String,
    from: String,
    to: String,
    from_side: &'static str,
    to_side: &'static str,
    label: String,
}

#[derive(Serialize)]
struct ExportFree {
    id: String,
    kind: &'static str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    group_id: Option<String>,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<&'static str>,
}

fn build_export_payload(
    board: &Board,
    assets: &AssetStore,
    options: &HtmlExportOptions,
) -> ExportPayload {
    let nodes = board
        .nodes
        .iter()
        .map(|node| {
            build_export_node(
                node,
                board.template,
                assets,
                &options.image_dims,
                options.lang,
            )
        })
        .collect();

    let edges = board
        .edges
        .iter()
        .map(|edge| ExportEdge {
            id: edge.id.to_string(),
            from: edge.from.to_string(),
            to: edge.to.to_string(),
            from_side: side_str(edge.from_side),
            to_side: side_str(edge.to_side),
            label: edge.label.clone(),
        })
        .collect();

    let frees = board
        .frees
        .iter()
        .map(|free| {
            let (kind, text, style) = match &free.content {
                FreeContent::Frame { title, style } => {
                    ("frame", title.clone(), Some(resolve_frame_style_slot(style)))
                }
                FreeContent::Label { text } => ("label", text.clone(), None),
                FreeContent::Shape {
                    shape: ShapeKind::Ellipse,
                } => ("ellipse", String::new(), None),
            };
            ExportFree {
                id: free.id.to_string(),
                kind,
                x: free.x,
                y: free.y,
                w: free.w,
                h: free.h,
                group_id: free.group_id.map(|g| g.to_string()),
                text,
                style,
            }
        })
        .collect();

    let steps = board
        .steps
        .iter()
        .map(|group| group.iter().map(|id| id.to_string()).collect())
        .collect();

    let default_theme = match options.theme_mode {
        None => "auto",
        Some(ThemeMode::Light) => "light",
        Some(ThemeMode::Dark) => "dark",
    };

    let chapters: Vec<ExportChapter> = board
        .effective_progress_segments(0)
        .segments
        .into_iter()
        .map(|seg| ExportChapter {
            title: seg.title,
            start_step: seg.start_step,
            end_step: seg.end_step,
            step_count: seg.step_count,
        })
        .collect();
    let show_progress = board.has_visible_progress();
    let step_titles: Vec<String> = (0..board.steps.len())
        .map(|idx| step_display_title(board, idx))
        .collect();
    let include_notes = options.include_notes && board.has_any_notes();
    let step_notes: Vec<String> = if include_notes {
        (0..board.steps.len())
            .map(|idx| board.step_note(idx).to_string())
            .collect()
    } else {
        Vec::new()
    };
    let lang = options.lang;
    let title = if options.title.trim().is_empty() {
        lang.html_default_title().to_string()
    } else {
        options.title.trim().to_string()
    };

    ExportPayload {
        title,
        default_theme,
        nodes,
        edges,
        frees,
        steps,
        step_titles,
        step_notes,
        has_notes: include_notes,
        chapters,
        show_progress,
        presenter_ui: ExportPresenterUi {
            title: lang.presenter_window_title(),
            current: lang.presenter_current_label(),
            up_next: lang.presenter_next_label(),
            notes: lang.presenter_notes_heading(),
            empty_note: lang.presenter_empty_note_hint(),
            ending_overview: lang.presenter_ending_overview_title(),
            end_of_deck: lang.presenter_end_of_deck(),
            overview: lang.presenter_overview_active(),
            standalone_hint: lang.html_presenter_standalone_hint(),
            prev: lang.html_hud_prev_title(),
            next: lang.html_hud_next_title(),
            theme: lang.html_hud_theme_title(),
        },
    }
}

fn build_chapter_progress_html(chapters: &[ExportChapter], initially_visible: bool) -> String {
    if chapters.is_empty() {
        return String::new();
    }
    let display_attr = if initially_visible {
        ""
    } else {
        " style=\"display:none\""
    };
    let mut html = String::with_capacity(512);
    let _ = writeln!(
        html,
        "  <div id=\"chapter-progress\" aria-label=\"Chapter progress\"{display_attr}>"
    );
    html.push_str("    <div class=\"cp-tracks\">\n");
    for (idx, ch) in chapters.iter().enumerate() {
        let weight = ch.step_count.max(1);
        let title_esc = escape_html(&ch.title);
        let _ = writeln!(
            html,
            "      <button type=\"button\" class=\"cp-seg\" data-ch-idx=\"{idx}\" data-start=\"{}\" style=\"flex:{weight} 1 0\" title=\"{title_esc}\"><span class=\"cp-track\"><span class=\"cp-fill\"></span></span><span class=\"cp-tip\">{title_esc}</span></button>",
            ch.start_step,
        );
    }
    html.push_str("    </div>\n");
    html.push_str("    <div id=\"cp-label\" class=\"cp-label\" style=\"display:none\"><span class=\"cp-dot\"></span><span id=\"cp-title\"></span></div>\n");
    html.push_str("  </div>");
    html
}

fn build_export_node(
    node: &Node,
    template: TemplateId,
    assets: &AssetStore,
    image_dims: &HashMap<String, (u32, u32)>,
    lang: Lang,
) -> ExportNode {
    let style_slot = resolve_style_slot(&node.style);
    let slot_r = style_radius(template, style_slot);
    let (kind, radius, no_ring, html) = match &node.content {
        NodeContent::Text {
            size,
            surface,
            align,
            markdown,
        } => {
            let radius = match surface {
                crate::model::CardSurface::Plain => slot_r.min(8.0),
                crate::model::CardSurface::Callout => slot_r.min(10.0),
                _ => slot_r,
            };
            let html = render_text_card_html(*size, *surface, *align, markdown, style_slot);
            (
                "text",
                radius,
                matches!(
                    surface,
                    crate::model::CardSurface::Plain | crate::model::CardSurface::Callout
                ),
                html,
            )
        }
        NodeContent::Sticky { markdown } => {
            let html = render_sticky_card_html(markdown, style_slot);
            ("sticky", slot_r, false, html)
        }
        NodeContent::Image {
            asset,
            frame,
            markdown,
            ..
        } => {
            let (_, _, _, outer_radius, _) =
                frame.geometry(14.0, slot_r, 8.0, !markdown.trim().is_empty());
            let html = render_image_card_html(
                node.w,
                asset.as_deref(),
                *frame,
                markdown,
                style_slot,
                assets,
                image_dims,
                lang,
            );
            ("image", outer_radius, false, html)
        }
        NodeContent::Code {
            lang,
            code,
            title,
            file,
            line_numbers,
        } => {
            let html = render_code_card_html(*lang, code, title, file, *line_numbers);
            ("code", code_outer_radius(template), false, html)
        }
        NodeContent::Stat { label, value, note } => {
            let html = render_stat_card_html(node.w, label, value, note, style_slot);
            ("stat", slot_r, false, html)
        }
        NodeContent::Bar { title, items } => {
            let html = render_bar_card_html(title, items, style_slot);
            ("bar", slot_r, false, html)
        }
        NodeContent::Stamp { text } => {
            let html = render_stamp_card_html(text, style_slot);
            ("stamp", 22.0, false, html)
        }
        NodeContent::Video {
            asset,
            poster,
            duration_ms,
            frame,
            playback,
            speed,
            trim_start_ms,
            trim_end_ms,
            muted,
            markdown,
        } => {
            let is_seamless = matches!(frame, VideoFrame::Seamless);
            let outer_radius = if is_seamless {
                seamless_video_outer_radius(slot_r)
            } else {
                let (_, _, _, r, _) =
                    frame.geometry(14.0, slot_r, 8.0, !markdown.trim().is_empty());
                r
            };
            let html = render_video_card_html(
                node.w,
                asset.as_deref(),
                poster.as_deref(),
                *duration_ms,
                *frame,
                *playback,
                *speed,
                *trim_start_ms,
                *trim_end_ms,
                *muted,
                markdown,
                style_slot,
                slot_r,
                assets,
                image_dims,
                lang,
            );
            ("video", outer_radius, is_seamless, html)
        }
    };

    let rotation = if matches!(node.content, NodeContent::Video { .. }) {
        0.0
    } else {
        node.rotation
    };

    ExportNode {
        id: node.id.to_string(),
        x: node.x,
        y: node.y,
        w: node.w,
        min_h: node.min_h,
        rotation,
        radius,
        no_ring,
        group_id: node.group_id.map(|g| g.to_string()),
        kind,
        style: style_slot.to_string(),
        html,
    }
}

fn resolve_style_slot(style: &StyleId) -> &'static str {
    match style.as_str() {
        StyleId::SOFT_ID => StyleId::SOFT_ID,
        StyleId::DARK_ID => StyleId::DARK_ID,
        StyleId::ACCENT_ID => StyleId::ACCENT_ID,
        StyleId::STICKY_ID => StyleId::STICKY_ID,
        StyleId::SAGE_ID => StyleId::SAGE_ID,
        StyleId::SKY_ID => StyleId::SKY_ID,
        StyleId::ROSE_ID => StyleId::ROSE_ID,
        StyleId::LAVENDER_ID => StyleId::LAVENDER_ID,
        _ => StyleId::DEFAULT_ID,
    }
}

fn resolve_frame_style_slot(style: &StyleId) -> &'static str {
    match style.as_str() {
        StyleId::SAGE_ID => StyleId::SAGE_ID,
        StyleId::SKY_ID => StyleId::SKY_ID,
        StyleId::ROSE_ID => StyleId::ROSE_ID,
        StyleId::LAVENDER_ID => StyleId::LAVENDER_ID,
        _ => StyleId::DEFAULT_ID,
    }
}

const fn style_radius(template: TemplateId, style_slot: &str) -> f32 {
    match template {
        TemplateId::Beige => match style_slot.as_bytes() {
            b"soft" | b"dark" | b"accent" | b"sage" | b"sky" | b"rose" | b"lavender" => 16.0,
            b"sticky" => 6.0,
            _ => 12.0,
        },
        TemplateId::Slate => match style_slot.as_bytes() {
            b"soft" | b"dark" | b"accent" | b"sage" | b"sky" | b"rose" | b"lavender" => 10.0,
            b"sticky" => 4.0,
            _ => 8.0,
        },
        TemplateId::Editorial => match style_slot.as_bytes() {
            b"sticky" => 2.0,
            _ => 3.0,
        },
    }
}

const fn code_outer_radius(template: TemplateId) -> f32 {
    match template {
        TemplateId::Beige => 12.0,
        TemplateId::Slate => 8.0,
        TemplateId::Editorial => 3.0,
    }
}

/// Subtle corner rounding matching desktop `seamless_video_corner_radius` (`10px`–`12px`).
const fn seamless_video_outer_radius(slot_r: f32) -> f32 {
    let min_clamped = if slot_r > 10.0 { slot_r } else { 10.0 };
    if min_clamped < 12.0 {
        min_clamped
    } else {
        12.0
    }
}

const fn side_str(side: Side) -> &'static str {
    match side {
        Side::Auto => "auto",
        Side::Top => "top",
        Side::Right => "right",
        Side::Bottom => "bottom",
        Side::Left => "left",
    }
}

fn render_text_card_html(
    size: TextSize,
    surface: crate::model::CardSurface,
    align: crate::model::TextAlign,
    markdown: &str,
    style_slot: &str,
) -> String {
    let size_class = match size {
        TextSize::S => "size-s",
        TextSize::M => "size-m",
        TextSize::L => "size-l",
    };
    let surface_class = match surface {
        crate::model::CardSurface::Solid => "",
        crate::model::CardSurface::Outline => " surface-outline",
        crate::model::CardSurface::Plain => " surface-plain",
        crate::model::CardSurface::Callout => " surface-callout",
    };
    let align_class = match align {
        crate::model::TextAlign::Left => "",
        crate::model::TextAlign::Center => " align-center",
    };
    let mut out = format!(
        "<div class=\"card-inner card-text style-{style_slot} {size_class}{surface_class}{align_class}\">"
    );
    append_markdown_blocks(&mut out, markdown);
    out.push_str("</div>");
    out
}

fn render_sticky_card_html(markdown: &str, style_slot: &str) -> String {
    let mut out = format!("<div class=\"card-inner card-sticky style-{style_slot}\">");
    append_markdown_blocks(&mut out, markdown);
    out.push_str("</div>");
    out
}

fn render_stat_card_html(
    node_w: f32,
    label: &str,
    value: &str,
    note: &str,
    style_slot: &str,
) -> String {
    let mut out = format!("<div class=\"card-inner card-stat style-{style_slot}\">");
    let label_t = label.trim();
    if !label_t.is_empty() {
        let _ = write!(
            out,
            "<div class=\"stat-label\">{}</div>",
            escape_html(label_t)
        );
    }
    let val_t = value.trim();
    let val_disp = if val_t.is_empty() { "—" } else { val_t };
    let val_sz = stat_value_font_size(val_disp, node_w);
    let empty_cls = if val_t.is_empty() { " is-empty" } else { "" };
    let _ = write!(
        out,
        "<div class=\"stat-value{empty_cls}\" style=\"font-size:{val_sz:.0}px\">{}</div>",
        escape_html(val_disp)
    );
    let note_t = note.trim();
    if !note_t.is_empty() {
        let _ = write!(out, "<div class=\"stat-note\">{}</div>", escape_html(note_t));
    }
    out.push_str("</div>");
    out
}

fn render_bar_card_html(title: &str, items: &[BarItem], style_slot: &str) -> String {
    let mut out = format!("<div class=\"card-inner card-bar style-{style_slot}\">");
    let title_t = title.trim();
    if !title_t.is_empty() {
        let _ = write!(out, "<div class=\"bar-title\">{}</div>", escape_html(title_t));
    }
    let max_val = items
        .iter()
        .map(|i| i.value.max(0.0))
        .fold(0.0_f32, f32::max);
    out.push_str("<div class=\"bar-list\">");
    if items.is_empty() {
        out.push_str("<div class=\"bar-row\"><div class=\"bar-track\"></div></div>");
    } else {
        for item in items {
            let ratio = if max_val > 0.0 {
                (item.value.max(0.0) / max_val).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let is_leader =
                max_val > 0.0 && (item.value.max(0.0) - max_val).abs() <= max_val * 0.001;
            let row_cls = if is_leader {
                "bar-row is-leader"
            } else {
                "bar-row"
            };
            let pct = (ratio * 100.0).clamp(0.0, 100.0);
            let _ = write!(
                out,
                "<div class=\"{row_cls}\"><div class=\"bar-head\"><span class=\"bar-lbl\">{}</span><span class=\"bar-val\">{}</span></div><div class=\"bar-track\">",
                escape_html(item.label.trim()),
                escape_html(&item.display_text()),
            );
            if pct > 0.0 {
                let _ = write!(
                    out,
                    "<div class=\"bar-fill\" style=\"width:{pct:.2}%\"></div>"
                );
            }
            out.push_str("</div></div>");
        }
    }
    out.push_str("</div></div>");
    out
}

fn render_stamp_card_html(text: &str, style_slot: &str) -> String {
    let label = if text.trim().is_empty() {
        "STAMP"
    } else {
        text.trim()
    };
    let empty_cls = if text.trim().is_empty() { " is-empty" } else { "" };
    format!(
        "<div class=\"card-inner card-stamp style-{style_slot}{empty_cls}\"><span>{}</span></div>",
        escape_html(label)
    )
}

#[allow(clippy::too_many_arguments)]
fn render_image_card_html(
    node_w: f32,
    asset: Option<&str>,
    frame: crate::model::ImageFrame,
    markdown: &str,
    style_slot: &str,
    assets: &AssetStore,
    image_dims: &HashMap<String, (u32, u32)>,
    lang: Lang,
) -> String {
    let blocks = parse_card_markdown(markdown);
    let has_caption = !blocks.is_empty();
    let (pad_x, _, _, _, _) = frame.geometry(14.0, 12.0, 8.0, has_caption);
    let inner_w = (node_w - pad_x * 2.0).max(20.0);
    let bytes = asset.and_then(|key| assets.get(key));
    let dims = asset.and_then(|key| {
        image_dims
            .get(key)
            .copied()
            .or_else(|| bytes.and_then(sniff_image_dimensions))
    });
    let natural_img_h = match dims {
        Some((iw, ih)) if iw > 0 && ih > 0 => {
            (inner_w * (ih as f32 / iw as f32)).clamp(120.0, 960.0)
        }
        _ => 236.0,
    };

    let has_img = asset.is_some() && bytes.is_some();
    let slot_class = if has_img {
        "img-slot has-img"
    } else {
        "img-slot"
    };
    let frame_class = match frame {
        crate::model::ImageFrame::None => "",
        crate::model::ImageFrame::Window => " img-frame-window",
        crate::model::ImageFrame::Polaroid => " img-frame-polaroid",
    };
    let cap_class = if has_caption { " has-caption" } else { "" };
    let mut out = format!(
        "<div class=\"card-inner card-image style-{style_slot}{frame_class}{cap_class}\">"
    );
    if frame == crate::model::ImageFrame::Window {
        out.push_str(
            "<div class=\"img-win-bar\"><span class=\"win-dot win-r\"></span><span class=\"win-dot win-y\"></span><span class=\"win-dot win-g\"></span></div><div class=\"img-win-body\">",
        );
    }
    let _ = write!(
        out,
        "<div class=\"{slot_class}\" style=\"min-height:{0:.1}px;flex:1 0 {0:.1}px\">",
        natural_img_h
    );
    if let (Some(key), Some(raw)) = (asset, bytes) {
        let mime = mime_for_asset_path(key, raw);
        let b64 = encode_base64(raw);
        let _ = write!(
            out,
            "<img src=\"data:{mime};base64,{b64}\" alt=\"\" draggable=\"false\">"
        );
    } else {
        let _ = write!(
            out,
            "<span class=\"img-placeholder\">{}</span>",
            escape_html(lang.inline_image_placeholder())
        );
    }
    out.push_str("</div>");

    if has_caption {
        out.push_str("<div class=\"img-caption\">");
        append_parsed_blocks(&mut out, &blocks);
        out.push_str("</div>");
    }
    if frame == crate::model::ImageFrame::Window {
        out.push_str("</div>");
    }
    out.push_str("</div>");
    out
}

#[allow(clippy::too_many_arguments)]
fn render_video_card_html(
    node_w: f32,
    asset: Option<&str>,
    poster: Option<&str>,
    duration_ms: u32,
    frame: VideoFrame,
    playback: VideoPlayback,
    speed: VideoSpeed,
    trim_start_ms: u32,
    trim_end_ms: u32,
    muted: bool,
    markdown: &str,
    style_slot: &str,
    slot_r: f32,
    assets: &AssetStore,
    image_dims: &HashMap<String, (u32, u32)>,
    lang: Lang,
) -> String {
    let is_seamless = matches!(frame, VideoFrame::Seamless);
    let blocks = if is_seamless {
        Vec::new()
    } else {
        parse_card_markdown(markdown)
    };
    let has_caption = !blocks.is_empty();
    let (pad_x, _, _, _, _) = frame.geometry(14.0, slot_r, 8.0, has_caption);
    let inner_w = (node_w - pad_x * 2.0).max(20.0);

    let video_bytes = asset.and_then(|key| assets.get(key));
    let poster_bytes = poster.and_then(|key| assets.get(key));
    let dims = poster
        .and_then(|key| {
            image_dims
                .get(key)
                .copied()
                .or_else(|| poster_bytes.and_then(sniff_image_dimensions))
        })
        .or_else(|| asset.and_then(|key| image_dims.get(key).copied()));
    let has_dims = dims.is_some_and(|(iw, ih)| iw > 0 && ih > 0);
    let natural_video_h = match dims {
        Some((iw, ih)) if iw > 0 && ih > 0 => {
            (inner_w * (ih as f32 / iw as f32)).clamp(120.0, 960.0)
        }
        _ => (inner_w * 9.0 / 16.0).clamp(160.0, 420.0),
    };

    let has_video = asset.is_some() && video_bytes.is_some();
    let has_poster = poster.is_some() && poster_bytes.is_some();
    let slot_class = if has_video || has_poster {
        "video-slot has-video"
    } else {
        "video-slot"
    };
    let playback_str = playback.as_str();
    let muted_flag = if muted { "1" } else { "0" };
    let cap_class = if has_caption { " has-caption" } else { "" };

    let mut out = match frame {
        VideoFrame::Seamless => format!(
            "<div class=\"card-inner card-video node-video node-video-seamless\" data-video-node=\"1\" data-suppress-chrome=\"1\" data-video-playback=\"{playback_str}\" data-video-muted=\"{muted_flag}\">"
        ),
        VideoFrame::Card => format!(
            "<div class=\"card-inner card-video node-video node-video-card style-{style_slot}{cap_class}\" data-video-node=\"1\" data-video-playback=\"{playback_str}\" data-video-muted=\"{muted_flag}\">"
        ),
        VideoFrame::Window => format!(
            "<div class=\"card-inner card-video node-video node-video-window style-{style_slot}{cap_class}\" data-video-node=\"1\" data-video-playback=\"{playback_str}\" data-video-muted=\"{muted_flag}\">"
        ),
    };

    if frame == VideoFrame::Window {
        out.push_str(
            "<div class=\"img-win-bar\"><span class=\"win-dot win-r\"></span><span class=\"win-dot win-y\"></span><span class=\"win-dot win-g\"></span></div><div class=\"img-win-body\">",
        );
    }

    let dims_attr = if has_dims {
        " data-has-dims=\"1\""
    } else {
        ""
    };
    let _ = write!(
        out,
        "<div class=\"{slot_class}\"{dims_attr} style=\"min-height:{0:.1}px;flex:1 0 {0:.1}px\">",
        natural_video_h
    );

    if let (Some(key), Some(raw)) = (asset, video_bytes) {
        let video_mime = video_mime_for_asset_path(key);
        let video_b64 = encode_base64(raw);
        let (norm_start_ms, norm_end_ms) = if duration_ms > 0 {
            normalize_video_trim(duration_ms, trim_start_ms, trim_end_ms)
        } else {
            (trim_start_ms, trim_end_ms)
        };
        let has_trim = norm_start_ms > 0 || norm_end_ms > 0;
        let muted_attr = if muted { " muted" } else { "" };
        // Only rely on native HTML `loop` when untrimmed; trimmed loops are enforced by player.js.
        let loop_attr = if playback == VideoPlayback::Loop && !has_trim {
            " loop"
        } else {
            ""
        };
        let speed_attr = if speed.is_default() {
            String::new()
        } else {
            format!(" data-video-speed=\"{}\"", speed.rate())
        };
        let trim_start_attr = if norm_start_ms > 0 {
            format!(
                " data-video-trim-start=\"{:.3}\"",
                norm_start_ms as f64 / 1000.0
            )
        } else {
            String::new()
        };
        let trim_end_attr = if norm_end_ms > 0 {
            format!(
                " data-video-trim-end=\"{:.3}\"",
                norm_end_ms as f64 / 1000.0
            )
        } else {
            String::new()
        };
        let poster_attr = if let (Some(p_key), Some(p_raw)) = (poster, poster_bytes) {
            let p_mime = mime_for_asset_path(p_key, p_raw);
            let p_b64 = encode_base64(p_raw);
            format!(" poster=\"data:{p_mime};base64,{p_b64}\"")
        } else {
            String::new()
        };
        let _ = write!(
            out,
            "<video class=\"video-media\" playsinline preload=\"metadata\"{muted_attr}{loop_attr}{poster_attr} data-video-node=\"1\" data-video-playback=\"{playback_str}\" data-video-muted=\"{muted_flag}\"{speed_attr}{trim_start_attr}{trim_end_attr} draggable=\"false\" src=\"data:{video_mime};base64,{video_b64}\"></video>"
        );
    } else if let (Some(p_key), Some(p_raw)) = (poster, poster_bytes) {
        let p_mime = mime_for_asset_path(p_key, p_raw);
        let p_b64 = encode_base64(p_raw);
        let _ = write!(
            out,
            "<img class=\"video-poster-fallback\" src=\"data:{p_mime};base64,{p_b64}\" alt=\"\" draggable=\"false\">"
        );
    } else {
        let _ = write!(
            out,
            "<div class=\"video-placeholder\"><span class=\"video-placeholder-badge\" aria-hidden=\"true\"><svg width=\"16\" height=\"16\" viewBox=\"0 0 24 24\" fill=\"currentColor\"><polygon points=\"8.5,5.5 19.5,12 8.5,18.5\"/></svg></span><span class=\"video-placeholder-text\">{}</span></div>",
            escape_html(lang.inline_video_placeholder())
        );
    }
    out.push_str("</div>");

    if has_caption {
        out.push_str("<div class=\"img-caption\">");
        append_parsed_blocks(&mut out, &blocks);
        out.push_str("</div>");
    }
    if frame == VideoFrame::Window {
        out.push_str("</div>");
    }
    out.push_str("</div>");
    out
}

fn render_code_card_html(
    lang: CodeLang,
    code: &str,
    title: &str,
    file: &str,
    line_numbers: bool,
) -> String {
    let mut out = String::from("<div class=\"card-inner card-code\">");
    out.push_str("<div class=\"code-header\"><div class=\"code-header-left\">");
    if !title.is_empty() {
        let _ = write!(out, "<span class=\"code-title\">{}</span>", escape_html(title));
    }
    if !file.is_empty() {
        let _ = write!(out, "<span class=\"code-file\">{}</span>", escape_html(file));
    }
    out.push_str("</div>");
    let _ = write!(
        out,
        "<span class=\"code-lang\">{}</span></div>",
        escape_html(lang.display_name())
    );

    out.push_str("<div class=\"code-surface\">");
    let raw_lines: Vec<&str> = code.split('\n').collect();
    let highlighted = highlight_code_lines(lang, code);

    for (idx, line) in raw_lines.iter().enumerate() {
        out.push_str("<div class=\"code-line\">");
        if line_numbers {
            let _ = write!(out, "<span class=\"code-ln\">{}</span>", idx + 1);
        }
        out.push_str("<span class=\"code-src\">");
        if line.is_empty() {
            out.push('\u{200B}');
        } else if let Some(spans) = highlighted.get(idx) {
            append_highlighted_code_line(&mut out, line, spans);
        } else {
            out.push_str(&escape_html(line));
        }
        out.push_str("</span></div>");
    }

    out.push_str("</div></div>");
    out
}

fn append_highlighted_code_line(
    out: &mut String,
    line: &str,
    spans: &[super::highlight::CodeSpan],
) {
    let mut cursor = 0usize;
    for sp in spans {
        if sp.range.start < cursor || sp.range.end > line.len() || sp.range.start >= sp.range.end {
            continue;
        }
        if sp.range.start > cursor {
            out.push_str(&escape_html(&line[cursor..sp.range.start]));
        }
        let cls = match sp.kind {
            CodeTokenKind::Keyword => "tok-kw",
            CodeTokenKind::String => "tok-str",
            CodeTokenKind::Function => "tok-fn",
            CodeTokenKind::Comment => "tok-cmt",
            CodeTokenKind::Property => "tok-prop",
            CodeTokenKind::Number => "tok-num",
            CodeTokenKind::Punctuation => "tok-punc",
            CodeTokenKind::ShellPrompt => "tok-sh-p",
            CodeTokenKind::ShellStatus => "tok-sh-s",
        };
        let _ = write!(
            out,
            "<span class=\"{cls}\">{}</span>",
            escape_html(&line[sp.range.clone()])
        );
        cursor = sp.range.end;
    }
    if cursor < line.len() {
        out.push_str(&escape_html(&line[cursor..]));
    }
}

fn append_markdown_blocks(out: &mut String, markdown: &str) {
    let blocks = parse_card_markdown(markdown);
    append_parsed_blocks(out, &blocks);
}

fn append_parsed_blocks(out: &mut String, blocks: &[MarkdownBlock]) {
    let mut prev_was_list = false;
    let mut has_prev = false;

    for block in blocks {
        let is_list = matches!(
            block,
            MarkdownBlock::BulletItem { .. }
                | MarkdownBlock::OrderedItem { .. }
                | MarkdownBlock::ChecklistItem { .. }
        );
        let gap_cls = if !has_prev {
            " md-first"
        } else if is_list && prev_was_list {
            " md-list-cont"
        } else {
            ""
        };

        match block {
            MarkdownBlock::Tag(tag) => {
                let _ = write!(out, "<div class=\"md-tag{gap_cls}\">{}</div>", escape_html(tag));
            }
            MarkdownBlock::Heading1(h1) => {
                let _ = write!(out, "<div class=\"md-h1{gap_cls}\">");
                append_inline_markup_html(out, h1);
                out.push_str("</div>");
            }
            MarkdownBlock::Heading2(h2) => {
                let _ = write!(out, "<div class=\"md-h2{gap_cls}\">");
                append_inline_markup_html(out, h2);
                out.push_str("</div>");
            }
            MarkdownBlock::Heading3(h3) => {
                let _ = write!(out, "<div class=\"md-h3{gap_cls}\">");
                append_inline_markup_html(out, h3);
                out.push_str("</div>");
            }
            MarkdownBlock::Divider => {
                let _ = write!(out, "<div class=\"md-hr{gap_cls}\"></div>");
            }
            MarkdownBlock::Table {
                headers,
                alignments,
                rows,
            } => {
                let align_cls = |c: usize| match alignments
                    .get(c)
                    .copied()
                    .unwrap_or(TableColAlign::Left)
                {
                    TableColAlign::Left => "ta-l",
                    TableColAlign::Center => "ta-c",
                    TableColAlign::Right => "ta-r",
                };
                let _ = write!(out, "<table class=\"md-table{gap_cls}\"><thead><tr>");
                for (c, h) in headers.iter().enumerate() {
                    let cls = align_cls(c);
                    let _ = write!(out, "<th class=\"{cls}\">");
                    append_inline_markup_html(out, h);
                    out.push_str("</th>");
                }
                out.push_str("</tr></thead><tbody>");
                for row in rows {
                    out.push_str("<tr>");
                    for (c, cell) in row.iter().take(headers.len()).enumerate() {
                        let cls = align_cls(c);
                        let _ = write!(out, "<td class=\"{cls}\">");
                        append_inline_markup_html(out, cell);
                        out.push_str("</td>");
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</tbody></table>");
            }
            MarkdownBlock::Paragraph(body) => {
                let _ = write!(out, "<div class=\"md-p{gap_cls}\">");
                append_inline_markup_html(out, body);
                out.push_str("</div>");
            }
            MarkdownBlock::BulletItem { indent, text } => {
                let sub_cls = if *indent > 0 { " md-li-sub" } else { "" };
                let bullet = if *indent > 0 { "◦" } else { "•" };
                let _ = write!(
                    out,
                    "<div class=\"md-li{sub_cls}{gap_cls}\"><span class=\"md-bullet\">{bullet}</span><span class=\"md-li-body\">"
                );
                append_inline_markup_html(out, text);
                out.push_str("</span></div>");
            }
            MarkdownBlock::OrderedItem {
                indent,
                number,
                text,
            } => {
                let sub_cls = if *indent > 0 { " md-li-sub" } else { "" };
                let _ = write!(
                    out,
                    "<div class=\"md-li{sub_cls}{gap_cls}\"><span class=\"md-num\">{number}</span><span class=\"md-li-body\">"
                );
                append_inline_markup_html(out, text);
                out.push_str("</span></div>");
            }
            MarkdownBlock::ChecklistItem {
                indent,
                checked,
                text,
            } => {
                let sub_cls = if *indent > 0 { " md-li-sub" } else { "" };
                let checked_cls = if *checked { " is-checked" } else { "" };
                let mark = if *checked { "✓" } else { "" };
                let _ = write!(
                    out,
                    "<div class=\"md-li md-check{sub_cls}{checked_cls}{gap_cls}\"><span class=\"md-cb{checked_cls}\">{mark}</span><span class=\"md-li-body\">"
                );
                append_inline_markup_html(out, text);
                out.push_str("</span></div>");
            }
        }

        has_prev = true;
        prev_was_list = is_list;
    }
}

fn append_inline_markup_html(out: &mut String, input: &str) {
    let parsed = parse_inline_markup(input);
    let mut cursor = 0usize;
    for span in &parsed.spans {
        if span.range.start < cursor
            || span.range.end > parsed.text.len()
            || span.range.start >= span.range.end
        {
            continue;
        }
        if span.range.start > cursor {
            out.push_str(&escape_html(&parsed.text[cursor..span.range.start]));
        }
        let seg = escape_html(&parsed.text[span.range.clone()]);
        match span.style {
            InlineStyle::Bold => {
                let _ = write!(out, "<strong class=\"md-b\">{seg}</strong>");
            }
            InlineStyle::Italic => {
                let _ = write!(out, "<em class=\"md-i\">{seg}</em>");
            }
            InlineStyle::Strikethrough => {
                let _ = write!(out, "<del class=\"md-s\">{seg}</del>");
            }
            InlineStyle::Highlight => {
                let _ = write!(out, "<mark class=\"md-mark\">{seg}</mark>");
            }
            InlineStyle::Code => {
                let _ = write!(out, "<code class=\"md-code\">{seg}</code>");
            }
            InlineStyle::Link => {
                if let Some(url) = &span.url {
                    let href = escape_html(url);
                    let raw_label = &parsed.text[span.range.clone()];
                    let arrow = if raw_label.ends_with('↗') || raw_label.ends_with('→') {
                        ""
                    } else {
                        "<span class=\"md-link-ext\" aria-hidden=\"true\">↗</span>"
                    };
                    let _ = write!(
                        out,
                        "<a class=\"md-link\" href=\"{href}\" target=\"_blank\" rel=\"noopener noreferrer\">{seg}{arrow}</a>"
                    );
                } else {
                    out.push_str(&seg);
                }
            }
            InlineStyle::BareLink => {
                if let Some(url) = &span.url {
                    let href = escape_html(url);
                    let _ = write!(
                        out,
                        "<a class=\"md-link-pill\" href=\"{href}\" target=\"_blank\" rel=\"noopener noreferrer\" title=\"{href}\"><span class=\"md-link-pill-label\">{seg}</span><span class=\"md-link-ext\" aria-hidden=\"true\">↗</span></a>"
                    );
                } else {
                    out.push_str(&seg);
                }
            }
        }
        cursor = span.range.end;
    }
    if cursor < parsed.text.len() {
        out.push_str(&escape_html(&parsed.text[cursor..]));
    }
}

// =============================================================================
// 角落署名静态快照（含内置矢量 SVG 与自定义 Logo Base64）
// =============================================================================

fn build_signature_html(board: &Board, options: &HtmlExportOptions) -> String {
    if !options.include_signature {
        return String::new();
    }
    let Some(sig) = options.signature.as_ref() else {
        return String::new();
    };
    let active: Vec<_> = sig
        .items
        .iter()
        .filter(|it| it.enabled && (!it.name.trim().is_empty() || !it.handle.trim().is_empty()))
        .collect();
    if active.is_empty() {
        return String::new();
    }

    let corner = board.signature.position.unwrap_or(sig.default_position);
    let corner_cls = match corner {
        Corner::BottomLeft => "sig-bl",
        Corner::BottomRight => "sig-br",
        Corner::TopLeft => "sig-tl",
        Corner::TopRight => "sig-tr",
    };
    let m = SignatureMetrics::base(sig.size);
    let is_col = sig.layout == SignatureLayout::Column;
    let layout_cls = if is_col { "sig-col" } else { "sig-row" };
    let container_gap = if is_col { m.col_gap } else { m.row_gap };

    let custom_data: Vec<Option<String>> = active
        .iter()
        .map(|it| {
            if it.platform == SignaturePlatform::Custom {
                it.custom_icon.as_deref().and_then(read_custom_icon_data_uri)
            } else {
                None
            }
        })
        .collect();

    let has_any_icon = active.iter().enumerate().any(|(idx, it)| match it.platform {
        SignaturePlatform::TextOnly => false,
        SignaturePlatform::Custom => custom_data[idx].is_some(),
        _ => true,
    });

    let mut out = format!(
        "  <div id=\"signature-overlay\" class=\"{corner_cls} {layout_cls}\" style=\"--sig-font:{:.1};--sig-handle:{:.1};--sig-icon:{:.1};--sig-slot-w:{:.1};--sig-icon-gap:{:.1};--sig-text-gap:{:.1};--sig-gap:{:.1}\">",
        m.font_px, m.handle_px, m.icon_px, m.icon_slot_w, m.icon_gap, m.text_gap, container_gap
    );

    for (idx, it) in active.iter().enumerate() {
        out.push_str("<div class=\"sig-item\">");
        let icon_html = match it.platform {
            SignaturePlatform::TextOnly => None,
            SignaturePlatform::Custom => custom_data[idx].as_ref().map(|uri| {
                format!(
                    "<img class=\"sig-custom-icon\" src=\"{uri}\" alt=\"\" draggable=\"false\">"
                )
            }),
            other => Some(platform_icon_svg(other)),
        };

        if is_col && has_any_icon {
            out.push_str("<span class=\"sig-icon-slot\">");
            if let Some(svg) = icon_html {
                out.push_str(&svg);
            }
            out.push_str("</span>");
        } else if let Some(svg) = icon_html {
            out.push_str(&svg);
        }

        out.push_str("<span class=\"sig-text\">");
        if !it.name.trim().is_empty() {
            let _ = write!(
                out,
                "<span class=\"sig-name\">{}</span>",
                escape_html(it.name.trim())
            );
        }
        if !it.handle.trim().is_empty() {
            let _ = write!(
                out,
                "<span class=\"sig-handle\">{}</span>",
                escape_html(it.handle.trim())
            );
        }
        out.push_str("</span></div>");
    }
    out.push_str("</div>");
    out
}

fn read_custom_icon_data_uri(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let mime = mime_for_asset_path(&path.to_string_lossy(), &bytes);
    Some(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

fn platform_icon_svg(platform: SignaturePlatform) -> String {
    match platform {
        SignaturePlatform::YouTube => String::from(
            "<svg class=\"sig-svg sig-svg-wide\" viewBox=\"0 0 28 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
             <path d=\"M14 0.4C20.5 0.4 23.5 0.7 24.6 1.4C26.6 2.5 27.6 5.4 27.6 10C27.6 14.6 26.6 17.5 24.6 18.6C23.5 19.3 20.5 19.6 14 19.6C7.5 19.6 4.5 19.3 3.4 18.6C1.4 17.5 0.4 14.6 0.4 10C0.4 5.4 1.4 2.5 3.4 1.4C4.5 0.7 7.5 0.4 14 0.4Z\" fill=\"#FF0000\"/>\
             <polygon points=\"11.1,5.8 18.6,10 11.1,14.2\" fill=\"#FFFFFF\"/>\
             </svg>",
        ),
        SignaturePlatform::X => String::from(
            "<svg class=\"sig-svg\" viewBox=\"0 0 20 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect width=\"20\" height=\"20\" rx=\"4.8\" fill=\"#0F1419\"/>\
             <rect x=\"0.4\" y=\"0.4\" width=\"19.2\" height=\"19.2\" rx=\"4.5\" stroke=\"rgba(255,255,255,0.18)\" stroke-width=\"0.8\"/>\
             <polygon points=\"14.1,4.4 15.7,4.4 5.9,15.6 4.3,15.6\" fill=\"#FFFFFF\"/>\
             <polygon points=\"4.3,4.4 8.2,4.4 15.8,15.6 11.9,15.6\" fill=\"#FFFFFF\"/>\
             <polygon points=\"5.75,5.5 7.25,5.5 14.35,14.5 12.85,14.5\" fill=\"#0F1419\"/>\
             </svg>",
        ),
        SignaturePlatform::Bilibili => String::from(
            "<svg class=\"sig-svg\" viewBox=\"0 0 20 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect width=\"20\" height=\"20\" rx=\"4.8\" fill=\"#00AEEC\"/>\
             <rect x=\"4.2\" y=\"7.2\" width=\"11.6\" height=\"8.2\" rx=\"2\" stroke=\"#FFFFFF\" stroke-width=\"1.45\"/>\
             <path d=\"M6.8 4.7L8.7 7.2M13.2 4.7L11.3 7.2M7.8 10.4V12.1M12.2 10.4V12.1\" stroke=\"#FFFFFF\" stroke-width=\"1.45\" stroke-linecap=\"round\"/>\
             </svg>",
        ),
        SignaturePlatform::Douyin => String::from(
            "<svg class=\"sig-svg\" viewBox=\"0 0 20 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect width=\"20\" height=\"20\" rx=\"4.8\" fill=\"#161823\"/>\
             <rect x=\"0.4\" y=\"0.4\" width=\"19.2\" height=\"19.2\" rx=\"4.5\" stroke=\"rgba(255,255,255,0.18)\" stroke-width=\"0.8\"/>\
             <circle cx=\"8.6\" cy=\"13\" r=\"2.5\" stroke=\"#FFFFFF\" stroke-width=\"1.7\"/>\
             <path d=\"M11.1 13V4.8C11.4 7 13 8.2 14.8 8.2\" stroke=\"#FFFFFF\" stroke-width=\"1.7\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\
             </svg>",
        ),
        SignaturePlatform::Xiaohongshu => String::from(
            "<svg class=\"sig-svg\" viewBox=\"0 0 20 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect width=\"20\" height=\"20\" rx=\"4.8\" fill=\"#FF2442\"/>\
             <rect x=\"5.2\" y=\"4.4\" width=\"9.6\" height=\"11.2\" rx=\"1.8\" stroke=\"#FFFFFF\" stroke-width=\"1.45\"/>\
             <path d=\"M7.6 8.2H12.4M7.6 11.4H11.2\" stroke=\"#FFFFFF\" stroke-width=\"1.45\" stroke-linecap=\"round\"/>\
             </svg>",
        ),
        SignaturePlatform::Website => String::from(
            "<svg class=\"sig-svg\" viewBox=\"0 0 20 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect width=\"20\" height=\"20\" rx=\"4.8\" fill=\"#1D1D1F\"/>\
             <rect x=\"0.4\" y=\"0.4\" width=\"19.2\" height=\"19.2\" rx=\"4.5\" stroke=\"rgba(255,255,255,0.18)\" stroke-width=\"0.8\"/>\
             <circle cx=\"10\" cy=\"10\" r=\"5.4\" stroke=\"#FFFFFF\" stroke-width=\"1.35\"/>\
             <path d=\"M4.7 10H15.3M10 4.6C12.8 6.8 12.8 13.2 10 15.4M10 4.6C7.2 6.8 7.2 13.2 10 15.4\" stroke=\"#FFFFFF\" stroke-width=\"1.35\" stroke-linecap=\"round\"/>\
             </svg>",
        ),
        SignaturePlatform::Email => String::from(
            "<svg class=\"sig-svg\" viewBox=\"0 0 20 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect width=\"20\" height=\"20\" rx=\"4.8\" fill=\"#1D1D1F\"/>\
             <rect x=\"0.4\" y=\"0.4\" width=\"19.2\" height=\"19.2\" rx=\"4.5\" stroke=\"rgba(255,255,255,0.18)\" stroke-width=\"0.8\"/>\
             <rect x=\"4.3\" y=\"6\" width=\"11.4\" height=\"8\" rx=\"1.4\" stroke=\"#FFFFFF\" stroke-width=\"1.4\"/>\
             <path d=\"M4.8 6.7L10 10.8L15.2 6.7\" stroke=\"#FFFFFF\" stroke-width=\"1.4\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\
             </svg>",
        ),
        SignaturePlatform::TextOnly | SignaturePlatform::Custom => String::new(),
    }
}

// =============================================================================
// 编码与嗅探工具（零额外第三方依赖）
// =============================================================================

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// 防止 JSON 中的 `</script>` 或特殊行分隔符破坏内联 `<script>` 块。
fn escape_json_for_script_tag(json: &str) -> String {
    json.replace("</", "<\\/")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn sanitize_css_color(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.starts_with('#')
        && (trimmed.len() == 7 || trimmed.len() == 4)
        && trimmed[1..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        trimmed.to_string()
    } else {
        "#007AFF".to_string()
    }
}

fn mime_for_asset_path(path: &str, bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return "image/png";
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return "image/jpeg";
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return "image/gif";
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return "image/webp";
    }
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

fn video_mime_for_asset_path(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        // Chrome and Firefox reject `video/quicktime` in `data:` URIs, whereas macOS H.264 `.mov`
        // screen recordings play cleanly across Chrome, Firefox, and Safari when labeled `video/mp4`.
        "mp4" | "m4v" | "mov" => "video/mp4",
        "webm" => "video/webm",
        _ => "video/mp4",
    }
}

// =============================================================================
// 内联 HTML HUD 片段、CSS 样式表与纯原生 JS 播放引擎
// =============================================================================

fn build_hud_html(
    lang: Lang,
    has_chapters: bool,
    show_presenter_btn: bool,
    has_videos: bool,
) -> String {
    let progress_btn = if has_chapters {
        format!(
            "\n      <button id=\"hud-progress\" class=\"hud-btn\" type=\"button\" title=\"{}\">\n        \
               <svg width=\"15\" height=\"15\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.75\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M4 8H8.2M10.2 8H14.4M16.4 8H20M4.3 14.5H4.5M7.6 14.5H14.6\"/></svg>\n      \
             </button>",
            escape_html(lang.html_hud_toggle_progress_title()),
        )
    } else {
        String::new()
    };
    let presenter_btn = if show_presenter_btn {
        format!(
            "\n      <button id=\"hud-presenter\" class=\"hud-btn\" type=\"button\" title=\"{}\">\n        \
               <svg width=\"15\" height=\"15\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.65\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><rect x=\"3\" y=\"4.5\" width=\"18\" height=\"12.5\" rx=\"2.2\"/><path d=\"M12.5 7.2V14.3M15 9H18.5M15 12.2H17.8M9.2 20H14.8\"/></svg>\n      \
             </button>",
            escape_html(lang.html_hud_presenter_title()),
        )
    } else {
        String::new()
    };
    let video_group = if has_videos {
        let play_tip = escape_html(&format!("{} (K)", lang.tip_hud_video_play_pause(false)));
        let pause_tip = escape_html(&format!("{} (K)", lang.tip_hud_video_play_pause(true)));
        let replay_tip = escape_html(&format!("{} (R)", lang.tip_hud_video_replay()));
        let unmute_tip = escape_html(&format!("{} (M)", lang.tip_hud_video_mute(true)));
        let mute_tip = escape_html(&format!("{} (M)", lang.tip_hud_video_mute(false)));
        format!(
            "\n      <div id=\"hud-video-group\" hidden>\n        \
               <div class=\"hud-sep\"></div>\n        \
               <button id=\"hud-video-play-pause\" class=\"hud-btn\" type=\"button\" title=\"{pause_tip}\" data-title-play=\"{play_tip}\" data-title-pause=\"{pause_tip}\">\n          \
                 <svg id=\"vid-play-ico\" style=\"display:none\" width=\"15\" height=\"15\" viewBox=\"0 0 24 24\" fill=\"currentColor\"><polygon points=\"8.5,5.5 19.5,12 8.5,18.5\"/></svg>\n          \
                 <svg id=\"vid-pause-ico\" width=\"15\" height=\"15\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.9\" stroke-linecap=\"round\"><path d=\"M8.8 6.2V17.8M15.2 6.2V17.8\"/></svg>\n        \
               </button>\n        \
               <button id=\"hud-video-replay\" class=\"hud-btn\" type=\"button\" title=\"{replay_tip}\">\n          \
                 <svg width=\"15\" height=\"15\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.65\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M6.2 8.2C9.8 3.6 18.8 5.4 18.8 12C18.8 18.8 9.4 20.2 6 16\"/><path d=\"M5.6 5L6 8.6L9.6 8\"/></svg>\n        \
               </button>\n        \
               <button id=\"hud-video-mute\" class=\"hud-btn\" type=\"button\" title=\"{unmute_tip}\" data-title-muted=\"{unmute_tip}\" data-title-unmuted=\"{mute_tip}\">\n          \
                 <svg id=\"vid-vol-off-ico\" width=\"15\" height=\"15\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.6\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M4.5 9.6H8L12.4 6V18L8 14.4H4.5Z\"/><path d=\"M15.6 9.5L20 14.5M20 9.5L15.6 14.5\"/></svg>\n          \
                 <svg id=\"vid-vol-on-ico\" style=\"display:none\" width=\"15\" height=\"15\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.6\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M4.5 9.6H8L12.4 6V18L8 14.4H4.5Z\"/><path d=\"M15.4 9.2Q17.4 12 15.4 14.8M17.8 6.8Q21 12 17.8 17.2\"/></svg>\n        \
               </button>\n      \
             </div>"
        )
    } else {
        String::new()
    };
    format!(
        r##"  <div id="hud-wrap">
    <div id="hud-bar">
      <button id="hud-prev" class="hud-btn" type="button" title="{prev}">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M14.5 6L8.5 12L14.5 18"/></svg>
      </button>
      <div id="hud-dots"></div>
      <div id="hud-counter"><span id="hud-cur">01</span><span id="hud-total"> / 01</span></div>
      <button id="hud-next" class="hud-btn" type="button" title="{next}">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M9.5 6L15.5 12L9.5 18"/></svg>
      </button>
      <div class="hud-sep"></div>
      <button id="hud-overview" class="hud-btn" type="button" title="{overview}">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 9V4.5H9M15 4.5H19.5V9M19.5 15V19.5H15M9 19.5H4.5V15"/></svg>
      </button>{progress_btn}{presenter_btn}
      <button id="hud-theme" class="hud-btn" type="button" title="{theme}">
        <svg id="theme-moon-ico" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="M20.2 14.3A8.5 8.5 0 0 1 9.7 3.8a8.5 8.5 0 1 0 10.5 10.5z"/></svg>
        <svg id="theme-sun-ico" style="display:none" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2.8v2.2M12 19v2.2M4.9 4.9l1.6 1.6M17.5 17.5l1.6 1.6M2.8 12H5M19 12h2.2M4.9 19.1l1.6-1.6M17.5 6.5l1.6-1.6"/></svg>
      </button>
      <button id="hud-fullscreen" class="hud-btn" type="button" title="{fullscreen}">
        <svg id="fs-enter-ico" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="M15 4.5H19.5V9M9 19.5H4.5V15M19.5 4.5L14 10M4.5 19.5L10 14"/></svg>
        <svg id="fs-exit-ico" style="display:none" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="M14 10H18.5V5.5M10 14H5.5V18.5M14 10L19.5 4.5M10 14L4.5 19.5"/></svg>
      </button>{video_group}
    </div>
    <div id="hud-zoom">100%</div>
  </div>
  <div id="empty-hint" style="display:none">{empty}</div>
"##,
        prev = escape_html(lang.html_hud_prev_title()),
        next = escape_html(lang.html_hud_next_title()),
        overview = escape_html(lang.html_hud_overview_title()),
        progress_btn = progress_btn,
        presenter_btn = presenter_btn,
        theme = escape_html(lang.html_hud_theme_title()),
        fullscreen = escape_html(lang.html_hud_fullscreen_title()),
        video_group = video_group,
        empty = escape_html(lang.html_empty_hint()),
    )
}

const THEME_BOOT_SCRIPT: &str = r##"<script>(function(){try{var p=new URLSearchParams(location.search).get('theme');var t=(p==='dark'||p==='light')?p:null;if(!t&&window.parent&&window.parent!==window){try{var d=window.parent.document;var els=[d.documentElement,d.body];for(var i=0;i<els.length&&!t;i++){var e=els[i];if(!e)continue;var a=(e.getAttribute('data-theme')||e.getAttribute('data-color-mode')||e.getAttribute('data-bs-theme')||e.getAttribute('data-mode')||'').toLowerCase();if(a.indexOf('dark')!==-1){t='dark';break;}if(a.indexOf('light')!==-1){t='light';break;}if(e.classList&&(e.classList.contains('dark')||e.classList.contains('theme-dark')||e.classList.contains('dark-mode'))){t='dark';break;}if(e.classList&&(e.classList.contains('light')||e.classList.contains('theme-light')||e.classList.contains('light-mode'))){t='light';break;}}if(!t&&d.documentElement){var cs=(window.parent.getComputedStyle(d.documentElement).colorScheme||'').trim().toLowerCase();if(cs==='dark'||cs==='light')t=cs;}}catch(_e){}}if(!t&&window.matchMedia&&window.matchMedia('(prefers-color-scheme: dark)').matches)t='dark';document.documentElement.dataset.theme=t==='dark'?'dark':'light';}catch(_e){}})();</script>
"##;

const PLAYER_CSS: &str = include_str!("player.css");
const PLAYER_JS: &str = include_str!("player.js");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::sample::{guide_board, sample_board};
    use crate::model::{Board, Node, NodeContent, SignatureItem};

    #[test]
    fn exports_sample_and_guide_boards_as_self_contained_offline_html() {
        let board = sample_board();
        let assets = AssetStore::new();
        let opts = HtmlExportOptions {
            title: "Agent 是如何工作的".into(),
            include_signature: false,
            signature: None,
            image_dims: HashMap::new(),
            accent_css: "#007AFF".into(),
            lang: Lang::Zh,
            theme_mode: None,
            include_notes: false,
        };

        let html = export_board_to_html(&board, &assets, &opts);
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<title>Agent 是如何工作的</title>"));
        // 零外部 CDN / 样式表 / 脚本链接（仅允许 SVG 标准 XML 命名空间声明）
        let without_svg_ns = html.replace("http://www.w3.org/2000/svg", "");
        assert!(!without_svg_ns.contains("http://"));
        assert!(!without_svg_ns.contains("https://"));
        // 含预渲染 Tree-sitter 语法高亮 token 与 Markdown 行内代码
        assert!(html.contains("tok-kw"));
        assert!(html.contains("tok-sh-p"));
        assert!(html.contains("md-code"));
        // 不含署名节点
        assert!(!html.contains("id=\"signature-overlay\""));

        let guide_assets =
            AssetStore::from_embedded(crate::model::sample::guide_embedded_assets(Lang::Zh));
        let guide_html = export_board_to_html(&guide_board(), &guide_assets, &opts);
        assert!(guide_html.contains("Telluma"));
        assert!(guide_html.contains("window.__TELLUMA_DATA__"));
        assert!(guide_html.contains("data:video/mp4;base64,"));
    }

    #[test]
    fn includes_or_excludes_signature_based_on_export_option() {
        let mut board = sample_board();
        // 即使画布自身关闭了默认署名，导出弹窗明确勾选“包含画布署名”也应按用户本次选择导出。
        board.signature.visible = false;
        board.signature.position = Some(Corner::TopRight);

        let sig = SignatureSettings {
            items: vec![SignatureItem {
                id: Uuid::new_v4(),
                platform: SignaturePlatform::YouTube,
                custom_icon: None,
                name: "Howie 频道".into(),
                handle: "@howie".into(),
                enabled: true,
            }],
            default_position: Corner::BottomLeft,
            size: TextSize::M,
            layout: SignatureLayout::Column,
        };

        let with_sig = export_board_to_html(
            &board,
            &AssetStore::new(),
            &HtmlExportOptions {
                title: "演示".into(),
                include_signature: true,
                signature: Some(sig.clone()),
                ..Default::default()
            },
        );
        assert!(with_sig.contains("id=\"signature-overlay\""));
        assert!(with_sig.contains("sig-tr"));
        assert!(with_sig.contains("--sig-font:18.0"));
        assert!(with_sig.contains("--ov-u:"));
        assert!(with_sig.contains("sig-svg-wide"));
        assert!(with_sig.contains("Howie 频道"));
        assert!(with_sig.contains("@howie"));
        assert!(with_sig.contains("#FF0000")); // 内联 YouTube SVG

        let without_sig = export_board_to_html(
            &board,
            &AssetStore::new(),
            &HtmlExportOptions {
                title: "演示".into(),
                include_signature: false,
                signature: Some(sig),
                ..Default::default()
            },
        );
        assert!(!without_sig.contains("id=\"signature-overlay\""));
        assert!(!without_sig.contains("Howie 频道"));
    }

    #[test]
    fn embeds_image_asset_as_base64_and_escapes_script_closing_tags() {
        // 构造一个最小的 1x1 合法 PNG 字节流
        let png_bytes: Vec<u8> = vec![
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01,
        ];
        assert_eq!(sniff_image_dimensions(&png_bytes), Some((2, 1)));

        let mut assets = AssetStore::new();
        let asset_key = assets.insert_bytes(png_bytes.clone(), "png");

        let mut board = Board::empty(TemplateId::Beige);
        let img_node = Node {
            id: crate::model::NodeId::new(),
            x: 0.0,
            y: 0.0,
            w: 400.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Image {
                asset: Some(asset_key),
                crop: None,
                frame: crate::model::ImageFrame::None,
                markdown: "# 含</script>标签的标题".into(),
            },
        };
        let id = img_node.id;
        board.nodes.push(img_node);
        board.steps.push(vec![id]);

        let html = export_board_to_html(&board, &assets, &HtmlExportOptions::default());
        assert!(html.contains("data:image/png;base64,"));
        // 原始 </script> 必须被安全转义，绝不能提前闭合内联脚本（仅允许 <head> 预检测与 <body> 播放脚本两个合法标签）
        assert!(!html.contains("含</script>标签"));
        assert_eq!(html.matches("</script>").count(), 2);
        assert_eq!(html.matches("<script>").count(), 2);
    }

    #[test]
    fn renders_new_semantic_styles_and_expanded_markdown_with_clickable_links() {
        let mut board = Board::empty(TemplateId::Beige);
        let node = Node {
            id: crate::model::NodeId::new(),
            x: 0.0,
            y: 0.0,
            w: 420.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::sage(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: crate::model::CardSurface::Solid,
                align: crate::model::TextAlign::Left,
                markdown: "\
# 新特性
---
看 *斜体*、~~划掉~~、==重点== 和 [官网](https://telluma.app)
- [x] 勾选完成
- [ ] 待办 https://example.com

| 列一 | 列二 |
| --- | ---: |
| 速度 | **120 FPS** |"
                    .into(),
            },
        };
        let id = node.id;
        board.nodes.push(node);
        board.steps.push(vec![id]);

        let html = export_board_to_html(&board, &AssetStore::new(), &HtmlExportOptions::default());
        assert!(html.contains("style-sage"));
        assert!(html.contains("md-hr"));
        assert!(html.contains("md-i"));
        assert!(html.contains("md-s"));
        assert!(html.contains("md-mark"));
        assert!(html.contains("md-cb is-checked"));
        assert!(html.contains("md-table"));
        assert!(html.contains(r#"class=\"md-link\" href=\"https://telluma.app\""#));
        assert!(html.contains(r#"class=\"md-link-pill\" href=\"https://example.com\""#));
        assert!(html.contains("md-link-ext"));
    }

    #[test]
    fn filename_and_extension_helpers_behave_cleanly() {
        assert_eq!(suggested_html_filename("AI 架构讲义"), "AI 架构讲义.html");
        assert_eq!(suggested_html_filename("   "), "未命名.html");
        assert_eq!(suggested_html_filename_for("   ", Lang::En), "Untitled.html");
        assert_eq!(
            ensure_html_extension(Path::new("/tmp/demo")),
            PathBuf::from("/tmp/demo.html")
        );
        assert_eq!(
            ensure_html_extension(Path::new("/tmp/demo.html")),
            PathBuf::from("/tmp/demo.html")
        );
        assert_eq!(
            ensure_html_extension(Path::new("/tmp/demo.HTM")),
            PathBuf::from("/tmp/demo.HTM")
        );
    }

    #[test]
    fn exports_localized_english_html_shell() {
        let mut board = Board::empty(TemplateId::Beige);
        let id = crate::model::NodeId::new();
        board.nodes.push(Node {
            id,
            x: 0.0,
            y: 0.0,
            w: 320.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Image {
                asset: None,
                markdown: String::new(),
                crop: None,
                frame: crate::model::ImageFrame::None,
            },
        });
        board.steps.push(vec![id]);

        let html = export_board_to_html(
            &board,
            &AssetStore::new(),
            &HtmlExportOptions {
                title: String::new(),
                lang: Lang::En,
                ..Default::default()
            },
        );
        assert!(html.contains(r#"<html lang="en" data-template="beige">"#));
        assert!(html.contains("<title>Telluma Presentation</title>"));
        assert!(html.contains("No playable cards on this board"));
        assert!(html.contains("Next step (→ / Space / PageDown)"));
        assert!(html.contains(r#"img-placeholder\">Image<"#));
    }

    #[test]
    fn exports_adaptive_and_explicit_theme_mode_html_with_hud_and_embed_sync() {
        let board = sample_board();
        // 默认模式：自动跟随系统 prefers-color-scheme、同源宿主 DOM、跨源 postMessage / ?theme=，并内置 HUD 切换按钮
        let auto_html = export_board_to_html(
            &board,
            &AssetStore::new(),
            &HtmlExportOptions {
                title: "Auto Demo".into(),
                lang: Lang::En,
                ..Default::default()
            },
        );
        assert!(auto_html.contains(r#"<html lang="en" data-template="beige">"#));
        assert!(auto_html.contains("\"default_theme\":\"auto\""));
        assert!(auto_html.contains("id=\"hud-theme\""));
        assert!(auto_html.contains("prefers-color-scheme: dark"));
        assert!(auto_html.contains("MutationObserver"));
        assert!(auto_html.contains("telluma-theme"));
        assert!(auto_html.contains("html[data-theme=\"dark\"]"));

        // 显式指定初始主题仍可生效
        let dark_html = export_board_to_html(
            &board,
            &AssetStore::new(),
            &HtmlExportOptions {
                title: "Dark Demo".into(),
                lang: Lang::En,
                theme_mode: Some(ThemeMode::Dark),
                ..Default::default()
            },
        );
        assert!(dark_html.contains(r#"<html lang="en" data-template="beige" data-theme="dark">"#));
        assert!(dark_html.contains("\"default_theme\":\"dark\""));

        let light_html = export_board_to_html(
            &board,
            &AssetStore::new(),
            &HtmlExportOptions {
                title: "Light Demo".into(),
                lang: Lang::En,
                theme_mode: Some(ThemeMode::Light),
                ..Default::default()
            },
        );
        assert!(light_html.contains(r#"<html lang="en" data-template="beige" data-theme="light">"#));
        assert!(light_html.contains("\"default_theme\":\"light\""));
    }

    #[test]
    fn releases_plain_wheel_and_vertical_touch_scroll_when_embedded_in_iframe() {
        let html = export_board_to_html(
            &sample_board(),
            &AssetStore::new(),
            &HtmlExportOptions::default(),
        );
        assert!(html.contains("get('standalone')"));
        assert!(html.contains("if (isStandaloneParam) return false;"));
        assert!(html.contains("window.self !== window.top"));
        assert!(html.contains("if (isEmbeddedPassive() && !ev.ctrlKey && !ev.metaKey)"));
        assert!(html.contains("stageEl.style.touchAction = (isEmbeddedPassive() && !freeCamera) ? 'pan-y' : 'none'"));
        assert!(html.contains("stageEl.addEventListener('touchcancel'"));
        assert!(html.contains("} else if (!isEmbeddedPassive() && absY >= 55"));
        assert!(html.contains("setHudVisible(isEmbeddedPassive() || hudInitialLocked"));
        assert!(html.contains("telluma-theme-changed"));
    }

    #[test]
    fn exports_chapter_progress_bar_only_when_enabled_with_chapters() {
        use crate::model::{Chapter, ChapterId};

        let mut board = sample_board();
        board.show_progress = true;
        // Enabled without chapters -> strictly omitted.
        let no_ch_html =
            export_board_to_html(&board, &AssetStore::new(), &HtmlExportOptions::default());
        assert!(!no_ch_html.contains("id=\"chapter-progress\""));
        assert!(no_ch_html.contains("\"chapters\":[]"));

        // Add chapters -> rendered with segments, HUD toggle button, and dark-mode template tokens.
        board.chapters = vec![
            Chapter {
                id: ChapterId::from_u128(1),
                title: "背景".into(),
                start_step: 0,
            },
            Chapter {
                id: ChapterId::from_u128(2),
                title: "核心原理".into(),
                start_step: 2,
            },
        ];
        let with_ch_html =
            export_board_to_html(&board, &AssetStore::new(), &HtmlExportOptions::default());
        assert!(with_ch_html.contains("id=\"chapter-progress\""));
        assert!(with_ch_html.contains("id=\"hud-progress\""));
        assert!(with_ch_html.contains("\"show_progress\":true"));
        assert!(with_ch_html.contains("核心原理"));
        assert!(with_ch_html.contains("html[data-theme=\"dark\"] .cp-track"));

        // Disabled with chapters -> initially hidden, while keeping the HUD toggle so viewers can reveal it.
        board.show_progress = false;
        let disabled_html =
            export_board_to_html(&board, &AssetStore::new(), &HtmlExportOptions::default());
        assert!(disabled_html.contains("id=\"chapter-progress\" aria-label=\"Chapter progress\" style=\"display:none\""));
        assert!(disabled_html.contains("id=\"hud-progress\""));
        assert!(disabled_html.contains("\"show_progress\":false"));
    }

    #[test]
    fn exports_heading3_and_two_level_nested_lists() {
        let mut board = Board::empty(crate::model::TemplateId::default());
        let node = crate::model::Node {
            id: crate::model::NodeId::from_u128(42),
            x: 0.0,
            y: 0.0,
            w: 420.0,
            min_h: 280.0,
            style: StyleId::default_slot(),
            rotation: 0.0,
            group_id: None,
            content: NodeContent::Text {
                markdown: "# 使用 `@telluma` ==重点==\n## H2\n### 三级标题\n- 一级项\n  - 二级项\n1. 有序一\n  1. 有序二"
                    .into(),
                size: TextSize::M,
                surface: crate::model::CardSurface::Solid,
                align: crate::model::TextAlign::Left,
            },
        };
        let id = node.id;
        board.nodes.push(node);
        board.steps.push(vec![id]);
        let html = export_board_to_html(&board, &AssetStore::new(), &HtmlExportOptions::default());
        assert!(html.contains(r#"<div class=\"md-h1 md-first\">使用 <code class=\"md-code\">@telluma<\/code> <mark class=\"md-mark\">重点<\/mark><\/div>"#));
        assert!(html.contains(r#"<div class=\"md-h3\">三级标题<\/div>"#));
        assert!(html.contains(r#"<div class=\"md-li md-li-sub md-list-cont\"><span class=\"md-bullet\">◦<\/span><span class=\"md-li-body\">二级项<\/span><\/div>"#));
        assert!(html.contains(r#"<div class=\"md-li md-li-sub md-list-cont\"><span class=\"md-num\">1<\/span><span class=\"md-li-body\">有序二<\/span><\/div>"#));
        assert!(html.contains(".md-li-sub {"));
        assert!(html.contains("--h3-size: 20.48px;"));
    }

    #[test]
    fn exports_semantic_frame_styles_in_light_and_dark_css() {
        let mut board = sample_board();
        if let Some(frame) = board.frees.iter_mut().find(|f| matches!(f.content, FreeContent::Frame { .. })) {
            frame.content = FreeContent::Frame {
                title: "推理核心".into(),
                style: StyleId::lavender(),
            };
        }
        let html = export_board_to_html(&board, &AssetStore::new(), &HtmlExportOptions::default());
        assert!(html.contains("\"style\":\"lavender\""));
        assert!(html.contains(".free-frame.frame-lavender"));
        assert!(html.contains("html[data-theme=\"dark\"] .free-frame.frame-lavender"));
    }

    #[test]
    fn exports_speaker_notes_conditionally_and_embeds_offline_presenter_sync() {
        let mut board = sample_board();
        board.step_notes = vec![
            "绝密口播稿：先用一句话抓住观众注意力".into(),
            "第二段讲稿：展开三块拼图".into(),
        ];

        // 1. Default (`include_notes: false`) -> 0 bytes of speaker notes leaked & no HUD presenter button.
        let audience_html =
            export_board_to_html(&board, &AssetStore::new(), &HtmlExportOptions::default());
        assert!(!audience_html.contains("绝密口播稿"));
        assert!(!audience_html.contains("\"step_notes\""));
        assert!(!audience_html.contains("id=\"hud-presenter\""));
        assert!(audience_html.contains("\"has_notes\":false"));
        // Offline `#presenter` shell & file://-safe postMessage sync (including `P` toggle close
        // and `beforeunload` cleanup) are embedded.
        assert!(audience_html.contains("location.hash === '#presenter'"));
        assert!(audience_html.contains("telluma-presenter"));
        assert!(audience_html.contains("k === 'p' || k === 'P'"));
        assert!(audience_html.contains("presenterWin.close()"));
        assert!(audience_html.contains("kind: 'closed'"));
        assert!(audience_html.contains("window.addEventListener('beforeunload'"));

        // 2. Opt-in (`include_notes: true`) -> speaker notes & HUD presenter trigger included.
        let speaker_html = export_board_to_html(
            &board,
            &AssetStore::new(),
            &HtmlExportOptions {
                include_notes: true,
                ..Default::default()
            },
        );
        assert!(speaker_html.contains("绝密口播稿：先用一句话抓住观众注意力"));
        assert!(speaker_html.contains("\"step_notes\""));
        assert!(speaker_html.contains("id=\"hud-presenter\""));
        assert!(speaker_html.contains("\"has_notes\":true"));

        // 3. Board without any notes + `include_notes: true` -> stays clean without empty notes or HUD button.
        board.step_notes.clear();
        let no_notes_html = export_board_to_html(
            &board,
            &AssetStore::new(),
            &HtmlExportOptions {
                include_notes: true,
                ..Default::default()
            },
        );
        assert!(!no_notes_html.contains("\"step_notes\""));
        assert!(!no_notes_html.contains("id=\"hud-presenter\""));
        assert!(no_notes_html.contains("\"has_notes\":false"));
    }

    #[test]
    fn exports_card_surfaces_center_align_and_image_frames() {
        use crate::model::{CardSurface, ImageFrame, TextAlign};

        let mut board = Board::empty(TemplateId::Beige);
        let n_plain = Node {
            id: crate::model::NodeId::from_u128(1),
            x: 0.0,
            y: 0.0,
            w: 480.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::accent(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::L,
                surface: CardSurface::Plain,
                align: TextAlign::Center,
                markdown: "# 无框居中标题".into(),
            },
        };
        let n_callout = Node {
            id: crate::model::NodeId::from_u128(2),
            x: 520.0,
            y: 0.0,
            w: 420.0,
            min_h: 0.0,
            rotation: -2.5,
            style: StyleId::sage(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: CardSurface::Callout,
                align: TextAlign::Left,
                markdown: "# 核心结论条".into(),
            },
        };
        let n_win = Node {
            id: crate::model::NodeId::from_u128(3),
            x: 0.0,
            y: 320.0,
            w: 420.0,
            min_h: 0.0,
            rotation: 2.5,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Image {
                asset: None,
                crop: None,
                frame: ImageFrame::Window,
                markdown: "# 窗口截图".into(),
            },
        };
        let n_pol = Node {
            id: crate::model::NodeId::from_u128(4),
            x: 520.0,
            y: 320.0,
            w: 400.0,
            min_h: 0.0,
            rotation: -2.5,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Image {
                asset: None,
                crop: None,
                frame: ImageFrame::Polaroid,
                markdown: String::new(),
            },
        };
        board.steps = vec![vec![n_plain.id], vec![n_callout.id], vec![n_win.id], vec![n_pol.id]];
        board.nodes = vec![n_plain, n_callout, n_win, n_pol];

        let html = export_board_to_html(&board, &AssetStore::new(), &HtmlExportOptions::default());
        assert!(html.contains("surface-plain align-center"));
        assert!(html.contains("\"no_ring\":true"));
        assert!(html.contains("surface-callout"));
        assert!(html.contains(
            "background: color-mix(in srgb, var(--callout-tint) var(--callout-bg-pct), var(--canvas-bg)) !important;"
        ));
        assert!(!html.contains(
            "background: color-mix(in srgb, var(--callout-tint) var(--callout-bg-pct), transparent)"
        ));
        assert!(!html.contains(".surface-callout::before"));
        assert!(html.contains(".card-text.size-m.surface-callout { padding: 25px 32px; }"));
        assert!(html.contains("img-frame-window has-caption"));
        assert!(html.contains("img-win-bar"));
        assert!(html.contains("img-frame-polaroid"));

        // Both Plain and Callout suppress play-mode outer focus ring (`no_ring: true`).
        let payload = build_export_payload(&board, &AssetStore::new(), &HtmlExportOptions::default());
        assert!(payload.nodes[0].no_ring, "Plain must set no_ring=true");
        assert!(payload.nodes[1].no_ring, "Callout must set no_ring=true");
        assert!(!payload.nodes[2].no_ring, "Image Window keeps focus ring");
    }

    #[test]
    fn html_export_renders_stat_bar_and_stamp_atomic_cards() {
        let mut board = Board::empty(TemplateId::Beige);
        let n_stat = Node {
            id: crate::model::NodeId::from_u128(11),
            x: 0.0,
            y: 0.0,
            w: 260.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Stat {
                label: "帧率".into(),
                value: "120 FPS".into(),
                note: "Metal 原生".into(),
            },
        };
        let n_bar = Node {
            id: crate::model::NodeId::from_u128(12),
            x: 320.0,
            y: 0.0,
            w: 380.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::soft(),
            group_id: None,
            content: NodeContent::Bar {
                title: "渲染对比".into(),
                items: vec![
                    BarItem {
                        label: "GPUI".into(),
                        value: 120.0,
                        display: "120 FPS".into(),
                    },
                    BarItem {
                        label: "Web".into(),
                        value: 60.0,
                        display: "60 FPS".into(),
                    },
                ],
            },
        };
        let n_stamp = Node {
            id: crate::model::NodeId::from_u128(13),
            x: 760.0,
            y: 0.0,
            w: 156.0,
            min_h: 0.0,
            rotation: -4.0,
            style: StyleId::accent(),
            group_id: None,
            content: NodeContent::Stamp {
                text: "已验证".into(),
            },
        };
        board.steps = vec![vec![n_stat.id], vec![n_bar.id], vec![n_stamp.id]];
        board.nodes = vec![n_stat, n_bar, n_stamp];

        let html = export_board_to_html(&board, &AssetStore::new(), &HtmlExportOptions::default());
        assert!(html.contains("card-stat"));
        assert!(html.contains("120 FPS"));
        assert!(html.contains("card-bar"));
        assert!(html.contains("width:100.00%"));
        assert!(html.contains("width:50.00%"));
        assert!(html.contains("card-stamp"));
        assert!(html.contains("已验证"));
    }

    #[test]
    fn html_export_supports_slate_and_editorial_templates() {
        for (tpl, attr, expected_radius) in [
            (TemplateId::Slate, "data-template=\"slate\"", "\"radius\":8.0"),
            (
                TemplateId::Editorial,
                "data-template=\"editorial\"",
                "\"radius\":3.0",
            ),
        ] {
            let mut board = Board::empty(tpl);
            let nid = crate::model::NodeId::from_u128(55);
            board.nodes.push(Node {
                id: nid,
                x: 0.0,
                y: 0.0,
                w: 400.0,
                min_h: 0.0,
                rotation: 0.0,
                style: StyleId::default_slot(),
                group_id: None,
                content: NodeContent::Text {
                    size: TextSize::M,
                    surface: crate::model::CardSurface::Solid,
                    align: crate::model::TextAlign::Left,
                    markdown: "# 模板测试".into(),
                },
            });
            board.steps = vec![vec![nid]];
            let html =
                export_board_to_html(&board, &AssetStore::new(), &HtmlExportOptions::default());
            assert!(html.contains(attr), "missing {attr}");
            assert!(html.contains(expected_radius), "missing {expected_radius}");
        }
    }

    #[test]
    fn exports_video_cards_across_seamless_card_and_window_frames_offline() {
        // Minimal valid 2x1 PNG poster bytes + mock MP4 / MOV / M4V bytes.
        let poster_png: Vec<u8> = vec![
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01,
        ];
        let mp4_bytes: Vec<u8> = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom".to_vec();
        let mov_bytes: Vec<u8> = b"\x00\x00\x00\x14ftypqt  \x00\x00\x00\x00qt  ".to_vec();
        let m4v_bytes: Vec<u8> = b"\x00\x00\x00\x18ftypM4V \x00\x00\x00\x00M4V isom".to_vec();

        let mut assets = AssetStore::new();
        let poster_key = assets.insert_bytes(poster_png, "png");
        let mp4_key = assets.insert_bytes(mp4_bytes, "mp4");
        let mov_key = assets.insert_bytes(mov_bytes, "mov");
        let m4v_key = assets.insert_bytes(m4v_bytes, "m4v");

        let mut board = Board::empty(TemplateId::Beige);
        let n_seamless = Node {
            id: crate::model::NodeId::from_u128(201),
            x: 0.0,
            y: 0.0,
            w: 560.0,
            min_h: 0.0,
            rotation: -2.5,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Video {
                asset: Some(mp4_key),
                poster: Some(poster_key.clone()),
                duration_ms: 4200,
                frame: VideoFrame::Seamless,
                playback: VideoPlayback::Hold,
                speed: VideoSpeed::X1_5,
                trim_start_ms: 500,
                trim_end_ms: 3500,
                muted: true,
                markdown: "# 无框不应渲染此标题".into(),
            },
        };
        let n_card = Node {
            id: crate::model::NodeId::from_u128(202),
            x: 620.0,
            y: 0.0,
            w: 520.0,
            min_h: 0.0,
            rotation: 2.5,
            style: StyleId::soft(),
            group_id: None,
            content: NodeContent::Video {
                asset: Some(mov_key),
                poster: Some(poster_key.clone()),
                duration_ms: 3000,
                frame: VideoFrame::Card,
                playback: VideoPlayback::Loop,
                speed: VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: false,
                markdown: "# 卡片模式说明 </script> 安全转义".into(),
            },
        };
        let n_window = Node {
            id: crate::model::NodeId::from_u128(203),
            x: 1200.0,
            y: 0.0,
            w: 540.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Video {
                asset: Some(m4v_key),
                poster: Some(poster_key),
                duration_ms: 5100,
                frame: VideoFrame::Window,
                playback: VideoPlayback::Hold,
                speed: VideoSpeed::X2,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: true,
                markdown: "## 录屏演示窗口".into(),
            },
        };
        let n_empty = Node {
            id: crate::model::NodeId::from_u128(204),
            x: 1800.0,
            y: 0.0,
            w: 480.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Video {
                asset: None,
                poster: None,
                duration_ms: 0,
                frame: VideoFrame::Seamless,
                playback: VideoPlayback::Hold,
                speed: VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: true,
                markdown: String::new(),
            },
        };

        board.steps = vec![
            vec![n_seamless.id],
            vec![n_card.id],
            vec![n_window.id],
            vec![n_empty.id],
        ];
        board.nodes = vec![n_seamless, n_card, n_window, n_empty];

        let html = export_board_to_html(&board, &assets, &HtmlExportOptions::default());

        // 100% single-file offline (zero external HTTP/HTTPS URLs beyond SVG XML namespace).
        let without_svg_ns = html.replace("http://www.w3.org/2000/svg", "");
        assert!(!without_svg_ns.contains("http://"));
        assert!(!without_svg_ns.contains("https://"));

        // Safe script-tag escaping inside video caption.
        assert!(!html.contains("卡片模式说明 </script>"));
        assert_eq!(html.matches("</script>").count(), 2);

        // Video MIME types (including `.mov` -> `video/mp4` for Chrome/Firefox) & Base64 poster embedding.
        assert_eq!(video_mime_for_asset_path("clip.mov"), "video/mp4");
        assert_eq!(video_mime_for_asset_path("clip.mp4"), "video/mp4");
        assert_eq!(video_mime_for_asset_path("clip.m4v"), "video/mp4");
        assert_eq!(video_mime_for_asset_path("clip.webm"), "video/webm");
        assert!(html.contains("data:video/mp4;base64,"));
        assert!(!html.contains("data:video/quicktime;base64,"));
        assert!(html.contains(r#"poster=\"data:image/png;base64,"#));
        assert!(html.contains(r#"playsinline preload=\"metadata\""#));
        assert!(!html.contains(r#"preload=\"auto\""#));
        assert!(!html.contains(" controls"));
        assert!(html.contains(".video-slot video.video-media,\n.video-slot img.video-media,\n.video-slot img.video-poster-fallback {\n  position: absolute;\n  inset: 0;\n  width: 100%;\n  height: 100%;\n  object-fit: contain;"));
        assert!(html.contains("function sanitizeMiniStageHtml("));

        // Playback / mute attributes & data-* flags.
        assert!(html.contains(r#"data-video-node=\"1\""#));
        assert!(html.contains(r#"data-video-playback=\"hold\""#));
        assert!(html.contains(r#"data-video-playback=\"loop\""#));
        assert!(html.contains(r#"data-video-muted=\"1\""#));
        assert!(html.contains(r#"data-video-muted=\"0\""#));
        assert!(html.contains(r#"data-video-speed=\"1.5\""#));
        assert!(html.contains(r#"data-video-speed=\"2\""#));
        assert!(html.contains(r#"data-video-trim-start=\"0.500\""#));
        assert!(html.contains(r#"data-video-trim-end=\"3.500\""#));
        assert!(html.contains(r#"preload=\"metadata\" muted "#));
        assert!(html.contains(r#"preload=\"metadata\" loop "#));

        // Seamless suppresses card chrome, focus ring, and rendered caption block;
        // video nodes always stay upright (`rotation: 0.0`) matching desktop.
        assert!(html.contains("node-video-seamless"));
        assert!(html.contains(r#"data-suppress-chrome=\"1\""#));
        assert!(html.contains("\"no_ring\":true"));
        assert!(!html.contains("\"rotation\":-2.5"));
        let payload = build_export_payload(&board, &assets, &HtmlExportOptions::default());
        assert_eq!(payload.nodes[0].rotation, 0.0);
        assert_eq!(payload.nodes[1].rotation, 0.0);
        let seamless_html = &payload.nodes[0].html;
        assert!(!seamless_html.contains("img-caption"));
        assert!(!seamless_html.contains("无框不应渲染此标题"));
        assert!(!seamless_html.contains("style-default"));
        assert!(seamless_html.contains("node-video-seamless"));
        assert!(seamless_html.contains("data-suppress-chrome=\"1\""));
        assert!(seamless_html.contains("poster=\"data:image/png;base64,"));
        assert!(seamless_html.contains("src=\"data:video/mp4;base64,"));
        assert!(!seamless_html.contains(" loop"));
        assert!(seamless_html.contains(" muted "));

        // Card renders surface + caption; Window renders 3-dot traffic lights + caption.
        let card_html = &payload.nodes[1].html;
        assert!(card_html.contains("node-video-card style-soft has-caption"));
        assert!(card_html.contains("img-caption"));
        assert!(card_html.contains("卡片模式说明"));
        assert!(card_html.contains(" loop "));
        assert!(!card_html.contains(" muted "));
        assert!(card_html.contains("src=\"data:video/mp4;base64,"));
        assert!(!card_html.contains("video/quicktime"));

        let window_html = &payload.nodes[2].html;
        assert!(window_html.contains("node-video-window style-default has-caption"));
        assert!(window_html.contains("img-win-bar"));
        assert!(window_html.contains("win-dot win-r"));
        assert!(window_html.contains("img-caption"));
        assert!(window_html.contains("录屏演示窗口"));
        assert!(window_html.contains("src=\"data:video/mp4;base64,"));

        // Empty video placeholder renders cleanly.
        let empty_html = &payload.nodes[3].html;
        assert!(empty_html.contains("video-placeholder"));
        assert!(!empty_html.contains("<video "));
        assert!(empty_html.contains(Lang::Zh.inline_video_placeholder()));

        // Template-aware radius for Seamless across Slate & Editorial (`10px`).
        for (tpl, expected_r) in [
            (TemplateId::Slate, "\"radius\":10.0"),
            (TemplateId::Editorial, "\"radius\":10.0"),
        ] {
            let mut b2 = Board::empty(tpl);
            let nid = crate::model::NodeId::from_u128(299);
            b2.nodes.push(Node {
                id: nid,
                x: 0.0,
                y: 0.0,
                w: 560.0,
                min_h: 0.0,
                rotation: 0.0,
                style: StyleId::default_slot(),
                group_id: None,
                content: NodeContent::Video {
                    asset: None,
                    poster: None,
                    duration_ms: 0,
                    frame: VideoFrame::Seamless,
                    playback: VideoPlayback::Hold,
                    speed: VideoSpeed::X1,
                    trim_start_ms: 0,
                    trim_end_ms: 0,
                    muted: true,
                    markdown: String::new(),
                },
            });
            b2.steps = vec![vec![nid]];
            let out = export_board_to_html(&b2, &AssetStore::new(), &HtmlExportOptions::default());
            assert!(out.contains(expected_r), "expected {expected_r} for {tpl:?}");
        }
    }

    #[test]
    fn exports_conditional_video_hud_controls_bilingual_tooltips_and_rkm_wiring() {
        // Non-video board omits `#hud-video-group`.
        let plain_html = export_board_to_html(
            &sample_board(),
            &AssetStore::new(),
            &HtmlExportOptions::default(),
        );
        assert!(!plain_html.contains("id=\"hud-video-group\""));

        // Board with a video card embeds conditional HUD controls + bilingual tooltips + R/K/M wiring.
        let mut board = Board::empty(TemplateId::Slate);
        let vid_id = crate::model::NodeId::from_u128(301);
        board.nodes.push(Node {
            id: vid_id,
            x: 0.0,
            y: 0.0,
            w: 560.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Video {
                asset: None,
                poster: None,
                duration_ms: 0,
                frame: VideoFrame::Card,
                playback: VideoPlayback::Hold,
                speed: VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: true,
                markdown: String::new(),
            },
        });
        board.steps = vec![vec![vid_id]];

        let zh_html = export_board_to_html(
            &board,
            &AssetStore::new(),
            &HtmlExportOptions {
                lang: Lang::Zh,
                ..Default::default()
            },
        );
        assert!(zh_html.contains("id=\"hud-video-group\" hidden"));
        assert!(zh_html.contains("id=\"hud-video-play-pause\""));
        assert!(zh_html.contains("id=\"hud-video-replay\""));
        assert!(zh_html.contains("id=\"hud-video-mute\""));
        assert!(zh_html.contains("暂停视频 (K)"));
        assert!(zh_html.contains("播放视频 (K)"));
        assert!(zh_html.contains("重播视频 (R)"));
        assert!(zh_html.contains("取消静音 (M)"));
        assert!(zh_html.contains("静音 (M)"));

        // R/K/M playback choreography & #presenter postMessage forwarding.
        assert!(zh_html.contains("doReplayVideo"));
        assert!(zh_html.contains("doTogglePauseVideo"));
        assert!(zh_html.contains("doToggleMuteVideo"));
        assert!(zh_html.contains("sendCmd('video-replay')"));
        assert!(zh_html.contains("sendCmd('video-pause')"));
        assert!(zh_html.contains("sendCmd('video-mute')"));
        assert!(zh_html.contains("syncPlayVideos"));

        let en_html = export_board_to_html(
            &board,
            &AssetStore::new(),
            &HtmlExportOptions {
                lang: Lang::En,
                ..Default::default()
            },
        );
        assert!(en_html.contains("Pause Video (K)"));
        assert!(en_html.contains("Play Video (K)"));
        assert!(en_html.contains("Replay Video (R)"));
        assert!(en_html.contains("Unmute (M)"));
        assert!(en_html.contains("Mute (M)"));
        assert!(en_html.contains(Lang::En.inline_video_placeholder()));
    }

    #[test]
    fn presenter_mini_stage_replaces_video_with_poster_and_keeps_video_upright() {
        let poster_png: Vec<u8> = vec![
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01,
        ];
        let mov_bytes: Vec<u8> = b"\x00\x00\x00\x14ftypqt  \x00\x00\x00\x00qt  ".to_vec();
        let mut assets = AssetStore::new();
        let poster_key = assets.insert_bytes(poster_png, "png");
        let mov_key = assets.insert_bytes(mov_bytes, "mov");

        let mut board = Board::empty(TemplateId::Beige);
        let vid_id = crate::model::NodeId::from_u128(401);
        board.nodes.push(Node {
            id: vid_id,
            x: 0.0,
            y: 0.0,
            w: 560.0,
            min_h: 0.0,
            rotation: -2.5,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Video {
                asset: Some(mov_key),
                poster: Some(poster_key),
                duration_ms: 2500,
                frame: VideoFrame::Card,
                playback: VideoPlayback::Hold,
                speed: VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: true,
                markdown: String::new(),
            },
        });
        board.steps = vec![vec![vid_id]];

        let payload = build_export_payload(&board, &assets, &HtmlExportOptions::default());
        assert_eq!(payload.nodes[0].rotation, 0.0);
        assert!(payload.nodes[0].html.contains(r#"preload="metadata""#));
        assert!(payload.nodes[0].html.contains(r#"src="data:video/mp4;base64,"#));

        let html = export_board_to_html(&board, &assets, &HtmlExportOptions::default());
        assert!(html.contains("el.innerHTML = sanitizeMiniStageHtml(n);"));
        // Only the main-stage builder uses raw `n.html`; `#presenter` mini-stage always sanitizes `<video>`.
        assert_eq!(html.matches("el.innerHTML = n.html;").count(), 1);
        assert!(html.contains(r#"<img class="video-media" src="' + posterSrc"#));
        assert!(html.contains("video-placeholder-badge"));
        assert!(html.contains("n.kind !== 'video'"));
    }
}
