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
    Board, CodeLang, Corner, FreeContent, MarkdownBlock, Node, NodeContent, ShapeKind, Side,
    SignatureLayout, SignaturePlatform, SignatureSettings, StyleId, TableColAlign, TemplateId,
    TextSize, ThemeMode, parse_card_markdown,
};

use super::highlight::{CodeTokenKind, InlineStyle, highlight_code_lines, parse_inline_markup};
use super::storage::AssetStore;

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
    let _template_id = board.template; // 当前版本为 TemplateId::Beige
    debug_assert_eq!(_template_id, TemplateId::Beige);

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

    let mut out = String::with_capacity(json_safe.len() + 39_000);
    let theme_attr = match options.theme_mode {
        Some(ThemeMode::Dark) => " data-theme=\"dark\"",
        Some(ThemeMode::Light) => " data-theme=\"light\"",
        None => "",
    };
    let _ = write!(
        out,
        "<!DOCTYPE html>\n<html lang=\"{}\"{theme_attr}>\n<head>\n<meta charset=\"UTF-8\">\n",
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
    out.push_str(&build_hud_html(lang, !payload.chapters.is_empty()));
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
    default_theme: &'static str,
    nodes: Vec<ExportNode>,
    edges: Vec<ExportEdge>,
    frees: Vec<ExportFree>,
    steps: Vec<Vec<String>>,
    chapters: Vec<ExportChapter>,
    show_progress: bool,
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
}

fn build_export_payload(
    board: &Board,
    assets: &AssetStore,
    options: &HtmlExportOptions,
) -> ExportPayload {
    let nodes = board
        .nodes
        .iter()
        .map(|node| build_export_node(node, assets, &options.image_dims, options.lang))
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
            let (kind, text) = match &free.content {
                FreeContent::Frame { title } => ("frame", title.clone()),
                FreeContent::Label { text } => ("label", text.clone()),
                FreeContent::Shape {
                    shape: ShapeKind::Ellipse,
                } => ("ellipse", String::new()),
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

    ExportPayload {
        default_theme,
        nodes,
        edges,
        frees,
        steps,
        chapters,
        show_progress,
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
    assets: &AssetStore,
    image_dims: &HashMap<String, (u32, u32)>,
    lang: Lang,
) -> ExportNode {
    let style_slot = resolve_style_slot(&node.style);
    let (kind, radius, html) = match &node.content {
        NodeContent::Text { size, markdown } => {
            let radius = style_radius(style_slot);
            let html = render_text_card_html(*size, markdown, style_slot);
            ("text", radius, html)
        }
        NodeContent::Sticky { markdown } => {
            let radius = style_radius(style_slot);
            let html = render_sticky_card_html(markdown, style_slot);
            ("sticky", radius, html)
        }
        NodeContent::Image { asset, markdown, .. } => {
            let radius = style_radius(style_slot);
            let html = render_image_card_html(
                node.w,
                asset.as_deref(),
                markdown,
                style_slot,
                assets,
                image_dims,
                lang,
            );
            ("image", radius, html)
        }
        NodeContent::Code {
            lang,
            code,
            title,
            file,
            line_numbers,
        } => {
            let html = render_code_card_html(*lang, code, title, file, *line_numbers);
            ("code", 12.0, html)
        }
    };

    ExportNode {
        id: node.id.to_string(),
        x: node.x,
        y: node.y,
        w: node.w,
        min_h: node.min_h,
        rotation: node.rotation,
        radius,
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

const fn style_radius(style_slot: &str) -> f32 {
    match style_slot.as_bytes() {
        b"soft" | b"dark" | b"accent" | b"sage" | b"sky" | b"rose" | b"lavender" => 16.0,
        b"sticky" => 6.0,
        _ => 12.0,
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

fn render_text_card_html(size: TextSize, markdown: &str, style_slot: &str) -> String {
    let size_class = match size {
        TextSize::S => "size-s",
        TextSize::M => "size-m",
        TextSize::L => "size-l",
    };
    let mut out = format!(
        "<div class=\"card-inner card-text style-{style_slot} {size_class}\">"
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

fn render_image_card_html(
    node_w: f32,
    asset: Option<&str>,
    markdown: &str,
    style_slot: &str,
    assets: &AssetStore,
    image_dims: &HashMap<String, (u32, u32)>,
    lang: Lang,
) -> String {
    let inner_w = (node_w - 28.0).max(20.0);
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
    let mut out = format!("<div class=\"card-inner card-image style-{style_slot}\">");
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

    let blocks = parse_card_markdown(markdown);
    if !blocks.is_empty() {
        out.push_str("<div class=\"img-caption\">");
        append_parsed_blocks(&mut out, &blocks);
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
                let _ = write!(out, "<div class=\"md-h1{gap_cls}\">{}</div>", escape_html(h1));
            }
            MarkdownBlock::Heading2(h2) => {
                let _ = write!(out, "<div class=\"md-h2{gap_cls}\">{}</div>", escape_html(h2));
            }
            MarkdownBlock::Heading3(h3) => {
                let _ = write!(out, "<div class=\"md-h3{gap_cls}\">{}</div>", escape_html(h3));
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
                    let _ = write!(
                        out,
                        "<a class=\"md-link\" href=\"{href}\" target=\"_blank\" rel=\"noopener noreferrer\">{seg}</a>"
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
    let (font_px, icon_px, item_gap) = match sig.size {
        TextSize::S => (12.0_f32, 15.0_f32, 10.0_f32),
        TextSize::M => (13.5_f32, 17.0_f32, 12.0_f32),
        TextSize::L => (15.5_f32, 20.0_f32, 14.0_f32),
    };
    let is_col = sig.layout == SignatureLayout::Column;
    let layout_cls = if is_col { "sig-col" } else { "sig-row" };
    let icon_slot_w = (icon_px * 1.40).round();
    let col_gap = (item_gap * 0.55).max(5.0);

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
        "  <div id=\"signature-overlay\" class=\"{corner_cls} {layout_cls}\" style=\"gap:{:.1}px\">",
        if is_col { col_gap } else { item_gap }
    );

    for (idx, it) in active.iter().enumerate() {
        out.push_str("<div class=\"sig-item\">");
        let icon_html = match it.platform {
            SignaturePlatform::TextOnly => None,
            SignaturePlatform::Custom => custom_data[idx].as_ref().map(|uri| {
                format!(
                    "<img class=\"sig-custom-icon\" src=\"{uri}\" alt=\"\" style=\"width:{icon_px:.0}px;height:{icon_px:.0}px\" draggable=\"false\">"
                )
            }),
            other => Some(platform_icon_svg(other, icon_px)),
        };

        if is_col && has_any_icon {
            let _ = write!(
                out,
                "<span class=\"sig-icon-slot\" style=\"width:{icon_slot_w:.0}px;height:{icon_px:.0}px\">"
            );
            if let Some(svg) = icon_html {
                out.push_str(&svg);
            }
            out.push_str("</span>");
        } else if let Some(svg) = icon_html {
            out.push_str(&svg);
        }

        if !it.name.trim().is_empty() {
            let _ = write!(
                out,
                "<span class=\"sig-name\" style=\"font-size:{font_px:.1}px\">{}</span>",
                escape_html(it.name.trim())
            );
        }
        if !it.handle.trim().is_empty() {
            let _ = write!(
                out,
                "<span class=\"sig-handle\" style=\"font-size:{:.1}px\">{}</span>",
                font_px - 0.5,
                escape_html(it.handle.trim())
            );
        }
        out.push_str("</div>");
    }
    out.push_str("</div>");
    out
}

fn read_custom_icon_data_uri(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let mime = mime_for_asset_path(&path.to_string_lossy(), &bytes);
    Some(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

fn platform_icon_svg(platform: SignaturePlatform, height_px: f32) -> String {
    let h = height_px.round();
    match platform {
        SignaturePlatform::YouTube => {
            let w = (height_px * 1.40).round();
            format!(
                "<svg class=\"sig-svg\" width=\"{w:.0}\" height=\"{h:.0}\" viewBox=\"0 0 28 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
                 <path d=\"M14 0.4C20.5 0.4 23.5 0.7 24.6 1.4C26.6 2.5 27.6 5.4 27.6 10C27.6 14.6 26.6 17.5 24.6 18.6C23.5 19.3 20.5 19.6 14 19.6C7.5 19.6 4.5 19.3 3.4 18.6C1.4 17.5 0.4 14.6 0.4 10C0.4 5.4 1.4 2.5 3.4 1.4C4.5 0.7 7.5 0.4 14 0.4Z\" fill=\"#FF0000\"/>\
                 <polygon points=\"11.1,5.8 18.6,10 11.1,14.2\" fill=\"#FFFFFF\"/>\
                 </svg>"
            )
        }
        SignaturePlatform::X => format!(
            "<svg class=\"sig-svg\" width=\"{h:.0}\" height=\"{h:.0}\" viewBox=\"0 0 20 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect width=\"20\" height=\"20\" rx=\"4.8\" fill=\"#0F1419\"/>\
             <polygon points=\"14.1,4.4 15.7,4.4 5.9,15.6 4.3,15.6\" fill=\"#FFFFFF\"/>\
             <polygon points=\"4.3,4.4 8.2,4.4 15.8,15.6 11.9,15.6\" fill=\"#FFFFFF\"/>\
             <polygon points=\"5.75,5.5 7.25,5.5 14.35,14.5 12.85,14.5\" fill=\"#0F1419\"/>\
             </svg>"
        ),
        SignaturePlatform::Bilibili => format!(
            "<svg class=\"sig-svg\" width=\"{h:.0}\" height=\"{h:.0}\" viewBox=\"0 0 20 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect width=\"20\" height=\"20\" rx=\"4.8\" fill=\"#00AEEC\"/>\
             <rect x=\"4.2\" y=\"7.2\" width=\"11.6\" height=\"8.2\" rx=\"2\" stroke=\"#FFFFFF\" stroke-width=\"1.45\"/>\
             <path d=\"M6.8 4.7L8.7 7.2M13.2 4.7L11.3 7.2M7.8 10.4V12.1M12.2 10.4V12.1\" stroke=\"#FFFFFF\" stroke-width=\"1.45\" stroke-linecap=\"round\"/>\
             </svg>"
        ),
        SignaturePlatform::Douyin => format!(
            "<svg class=\"sig-svg\" width=\"{h:.0}\" height=\"{h:.0}\" viewBox=\"0 0 20 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect width=\"20\" height=\"20\" rx=\"4.8\" fill=\"#161823\"/>\
             <circle cx=\"8.6\" cy=\"13\" r=\"2.5\" stroke=\"#FFFFFF\" stroke-width=\"1.7\"/>\
             <path d=\"M11.1 13V4.8C11.4 7 13 8.2 14.8 8.2\" stroke=\"#FFFFFF\" stroke-width=\"1.7\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\
             </svg>"
        ),
        SignaturePlatform::Xiaohongshu => format!(
            "<svg class=\"sig-svg\" width=\"{h:.0}\" height=\"{h:.0}\" viewBox=\"0 0 20 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect width=\"20\" height=\"20\" rx=\"4.8\" fill=\"#FF2442\"/>\
             <rect x=\"5.2\" y=\"4.4\" width=\"9.6\" height=\"11.2\" rx=\"1.8\" stroke=\"#FFFFFF\" stroke-width=\"1.45\"/>\
             <path d=\"M7.6 8.2H12.4M7.6 11.4H11.2\" stroke=\"#FFFFFF\" stroke-width=\"1.45\" stroke-linecap=\"round\"/>\
             </svg>"
        ),
        SignaturePlatform::Website => format!(
            "<svg class=\"sig-svg\" width=\"{h:.0}\" height=\"{h:.0}\" viewBox=\"0 0 20 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect width=\"20\" height=\"20\" rx=\"4.8\" fill=\"#1D1D1F\"/>\
             <circle cx=\"10\" cy=\"10\" r=\"5.4\" stroke=\"#FFFFFF\" stroke-width=\"1.35\"/>\
             <path d=\"M4.7 10H15.3M10 4.6C12.8 6.8 12.8 13.2 10 15.4M10 4.6C7.2 6.8 7.2 13.2 10 15.4\" stroke=\"#FFFFFF\" stroke-width=\"1.35\" stroke-linecap=\"round\"/>\
             </svg>"
        ),
        SignaturePlatform::Email => format!(
            "<svg class=\"sig-svg\" width=\"{h:.0}\" height=\"{h:.0}\" viewBox=\"0 0 20 20\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\
             <rect width=\"20\" height=\"20\" rx=\"4.8\" fill=\"#1D1D1F\"/>\
             <rect x=\"4.3\" y=\"6\" width=\"11.4\" height=\"8\" rx=\"1.4\" stroke=\"#FFFFFF\" stroke-width=\"1.4\"/>\
             <path d=\"M4.8 6.7L10 10.8L15.2 6.7\" stroke=\"#FFFFFF\" stroke-width=\"1.4\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\
             </svg>"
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

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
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

/// 轻量级嗅探 PNG / GIF / JPEG 像素宽高（用于未传入 `image_dims` 时精确计算图片槽初始高度）。
fn sniff_image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    // PNG: IHDR chunk starts at byte 16..24 (big-endian u32 w, h).
    if bytes.len() >= 24 && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    // GIF: logical screen descriptor at bytes 6..10 (little-endian u16 w, h).
    if bytes.len() >= 10 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
        let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    // JPEG: scan SOF0..SOF3 markers for frame dimensions.
    if bytes.len() >= 4 && bytes[0] == 0xff && bytes[1] == 0xd8 {
        let mut i = 2usize;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xff {
                i += 1;
                continue;
            }
            while i < bytes.len() && bytes[i] == 0xff {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let marker = bytes[i];
            i += 1;
            if marker == 0xd9 || marker == 0xda {
                break;
            }
            if i + 2 > bytes.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
            if seg_len < 2 || i + seg_len > bytes.len() {
                break;
            }
            if matches!(marker, 0xc0 | 0xc1 | 0xc2 | 0xc3) && seg_len >= 7 {
                let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                if w > 0 && h > 0 {
                    return Some((w, h));
                }
            }
            i += seg_len;
        }
    }
    None
}

// =============================================================================
// 内联 HTML HUD 片段、CSS 样式表与纯原生 JS 播放引擎
// =============================================================================

fn build_hud_html(lang: Lang, has_chapters: bool) -> String {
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
      </button>{progress_btn}
      <button id="hud-theme" class="hud-btn" type="button" title="{theme}">
        <svg id="theme-moon-ico" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="M20.2 14.3A8.5 8.5 0 0 1 9.7 3.8a8.5 8.5 0 1 0 10.5 10.5z"/></svg>
        <svg id="theme-sun-ico" style="display:none" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2.8v2.2M12 19v2.2M4.9 4.9l1.6 1.6M17.5 17.5l1.6 1.6M2.8 12H5M19 12h2.2M4.9 19.1l1.6-1.6M17.5 6.5l1.6-1.6"/></svg>
      </button>
      <button id="hud-fullscreen" class="hud-btn" type="button" title="{fullscreen}">
        <svg id="fs-enter-ico" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="M15 4.5H19.5V9M9 19.5H4.5V15M19.5 4.5L14 10M4.5 19.5L10 14"/></svg>
        <svg id="fs-exit-ico" style="display:none" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="M14 10H18.5V5.5M10 14H5.5V18.5M14 10L19.5 4.5M10 14L4.5 19.5"/></svg>
      </button>
    </div>
    <div id="hud-zoom">100%</div>
  </div>
  <div id="empty-hint" style="display:none">{empty}</div>
"##,
        prev = escape_html(lang.html_hud_prev_title()),
        next = escape_html(lang.html_hud_next_title()),
        overview = escape_html(lang.html_hud_overview_title()),
        progress_btn = progress_btn,
        theme = escape_html(lang.html_hud_theme_title()),
        fullscreen = escape_html(lang.html_hud_fullscreen_title()),
        empty = escape_html(lang.html_empty_hint()),
    )
}

const THEME_BOOT_SCRIPT: &str = r##"<script>(function(){try{var p=new URLSearchParams(location.search).get('theme');var t=(p==='dark'||p==='light')?p:null;if(!t&&window.parent&&window.parent!==window){try{var d=window.parent.document;var els=[d.documentElement,d.body];for(var i=0;i<els.length&&!t;i++){var e=els[i];if(!e)continue;var a=(e.getAttribute('data-theme')||e.getAttribute('data-color-mode')||e.getAttribute('data-bs-theme')||e.getAttribute('data-mode')||'').toLowerCase();if(a.indexOf('dark')!==-1){t='dark';break;}if(a.indexOf('light')!==-1){t='light';break;}if(e.classList&&(e.classList.contains('dark')||e.classList.contains('theme-dark')||e.classList.contains('dark-mode'))){t='dark';break;}if(e.classList&&(e.classList.contains('light')||e.classList.contains('theme-light')||e.classList.contains('light-mode'))){t='light';break;}}if(!t&&d.documentElement){var cs=(window.parent.getComputedStyle(d.documentElement).colorScheme||'').trim().toLowerCase();if(cs==='dark'||cs==='light')t=cs;}}catch(_e){}}if(!t&&window.matchMedia&&window.matchMedia('(prefers-color-scheme: dark)').matches)t='dark';document.documentElement.dataset.theme=t==='dark'?'dark':'light';}catch(_e){}})();</script>
"##;

const PLAYER_CSS: &str = r##"
*, *::before, *::after { box-sizing: border-box; }
html, body {
  margin: 0;
  padding: 0;
  width: 100%;
  height: 100%;
  overflow: hidden;
  background: #faf9f5;
  color: #141413;
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", "Segoe UI", sans-serif;
  -webkit-font-smoothing: antialiased;
  -moz-osx-font-smoothing: grayscale;
}
:root {
  --font-mono: "SF Mono", Menlo, Monaco, Consolas, "Liberation Mono", ui-monospace, monospace;
  --canvas-bg: #faf9f5;
  --highlight: #cc785c;
  --edge-pending: #d4cabb;
  --ghost-outline: #6c6a64;
  --label-border: #e6dfd8;
  --frame-border: #c9bfae;
  --frame-fill: rgba(239, 233, 222, 0.35);
  --frame-label: #3d3d3a;
  --shape-stroke: #cc785c;
}
#stage {
  position: relative;
  width: 100vw;
  height: 100vh;
  height: 100dvh;
  overflow: hidden;
  cursor: grab;
  touch-action: none;
  user-select: none;
  -webkit-user-select: none;
  -webkit-touch-callout: none;
  -webkit-tap-highlight-color: transparent;
  background: var(--canvas-bg);
}
#stage.grabbing, #stage.grabbing * {
  cursor: grabbing !important;
}
#stage.cursor-hidden, #stage.cursor-hidden * {
  cursor: none !important;
}
#dot-grid {
  position: fixed;
  inset: 0;
  pointer-events: none;
  background-image: radial-gradient(circle, rgba(20, 20, 19, 0.18) 1.25px, transparent 1.35px);
  background-repeat: repeat;
  will-change: background-position, background-size, opacity;
}
#world {
  position: absolute;
  left: 0;
  top: 0;
  width: 0;
  height: 0;
  transform-origin: 0 0;
  will-change: transform;
}
#frames-layer, #edge-labels-layer, #nodes-layer, #fg-frees-layer {
  position: absolute;
  left: 0;
  top: 0;
  width: 0;
  height: 0;
}
#edges-svg {
  position: absolute;
  overflow: visible;
  pointer-events: none;
}

/* 自由分组框 */
.free-frame {
  position: absolute;
  border-radius: 28px;
  background: var(--frame-fill);
  border: 1.5px dashed var(--frame-border);
  pointer-events: none;
}
.free-frame-pill {
  position: absolute;
  left: 24px;
  top: 0;
  transform: translateY(-50%);
  padding: 4px 12px;
  border-radius: 999px;
  background: var(--canvas-bg);
  border: 1px solid var(--label-border);
  color: var(--frame-label);
  font-size: 13px;
  font-weight: 500;
  line-height: 1.35;
  white-space: nowrap;
}

/* 自由文字标签与椭圆圈注 */
.free-label {
  position: absolute;
  font-size: 34px;
  font-weight: 600;
  line-height: 1.3;
  color: var(--frame-label);
  white-space: pre;
  pointer-events: none;
}
.free-ellipse {
  position: absolute;
  overflow: visible;
  pointer-events: none;
}

/* 连线标签胶囊 */
.edge-label {
  position: absolute;
  transform: translate(-50%, -50%);
  padding: 5px 12px;
  border-radius: 999px;
  background: var(--canvas-bg);
  border: 1px solid var(--label-border);
  color: var(--frame-label);
  font-size: 14px;
  font-weight: 500;
  line-height: 1.35;
  white-space: nowrap;
  pointer-events: none;
}

/* 卡片容器与播放状态环 */
.card-node {
  position: absolute;
  display: flex;
  flex-direction: column;
  transform-origin: center center;
  will-change: transform, opacity;
}
.card-node.clickable {
  cursor: pointer;
}
.card-peek-ring {
  position: absolute;
  inset: -6px;
  border-radius: calc(var(--card-radius, 12px) + 6px);
  border: 2px dashed var(--highlight);
  pointer-events: none;
  opacity: 0;
}
.card-ghost-ring {
  position: absolute;
  inset: 0;
  border-radius: var(--card-radius, 12px);
  border: 1.5px dashed var(--ghost-outline);
  pointer-events: none;
  opacity: 0;
}

/* 卡片样式色板（与 Template::beige 1:1 对齐） */
.card-inner {
  width: 100%;
  flex: 1 0 auto;
  border-radius: var(--card-radius, 12px);
}
.style-default {
  --c-bg: #ffffff;
  --c-border: #e6dfd8;
  --c-text: #141413;
  --c-tag: #6c6a64;
  --c-body: #3d3d3a;
  --c-num: var(--c-tag);
  --c-code-fg: #a9583e;
  --c-code-bg: rgba(20, 20, 19, 0.06);
  --c-mark-bg: rgba(247, 214, 118, 0.50);
  --c-link: #a9583e;
  --c-cb-fg: #ffffff;
  background: var(--c-bg);
  border: 1px solid var(--c-border);
}
.style-soft {
  --c-bg: #efe9de;
  --c-text: #141413;
  --c-tag: #6c6a64;
  --c-body: #3d3d3a;
  --c-num: var(--c-tag);
  --c-code-fg: #a9583e;
  --c-code-bg: rgba(20, 20, 19, 0.06);
  --c-mark-bg: rgba(247, 214, 118, 0.50);
  --c-link: #a9583e;
  --c-cb-fg: #ffffff;
  background: var(--c-bg);
}
.style-dark {
  --c-bg: #181715;
  --c-text: #faf9f5;
  --c-tag: #a09d96;
  --c-body: #d9d6cf;
  --c-num: var(--c-tag);
  --c-code-fg: #e8a55a;
  --c-code-bg: rgba(255, 255, 255, 0.12);
  --c-mark-bg: rgba(232, 165, 90, 0.28);
  --c-link: #9bc4e2;
  --c-cb-fg: #181715;
  background: var(--c-bg);
}
.style-accent {
  --c-bg: #b85c3f;
  --c-text: #ffffff;
  --c-tag: rgba(255, 255, 255, 0.76);
  --c-body: rgba(255, 255, 255, 0.92);
  --c-num: rgba(255, 255, 255, 0.85);
  --c-code-fg: #ffffff;
  --c-code-bg: rgba(0, 0, 0, 0.18);
  --c-mark-bg: rgba(255, 255, 255, 0.28);
  --c-link: #ffffff;
  --c-cb-fg: #b85c3f;
  background: var(--c-bg);
}
.style-sticky {
  --c-bg: #f6e6c6;
  --c-text: #141413;
  --c-tag: #6b5a3a;
  --c-body: #141413;
  --c-num: var(--c-tag);
  --c-code-fg: #a9583e;
  --c-code-bg: rgba(20, 20, 19, 0.06);
  --c-mark-bg: rgba(247, 214, 118, 0.50);
  --c-link: #a9583e;
  --c-cb-fg: #ffffff;
  background: var(--c-bg);
}
.style-sage {
  --c-bg: #e3ece3;
  --c-text: #141413;
  --c-tag: #4f6b52;
  --c-body: #2c3a2e;
  --c-num: var(--c-tag);
  --c-code-fg: #a9583e;
  --c-code-bg: rgba(20, 20, 19, 0.06);
  --c-mark-bg: rgba(247, 214, 118, 0.50);
  --c-link: #a9583e;
  --c-cb-fg: #ffffff;
  background: var(--c-bg);
}
.style-sky {
  --c-bg: #e3ebf2;
  --c-text: #141413;
  --c-tag: #4a647a;
  --c-body: #2b3844;
  --c-num: var(--c-tag);
  --c-code-fg: #a9583e;
  --c-code-bg: rgba(20, 20, 19, 0.06);
  --c-mark-bg: rgba(247, 214, 118, 0.50);
  --c-link: #a9583e;
  --c-cb-fg: #ffffff;
  background: var(--c-bg);
}
.style-rose {
  --c-bg: #f4e4e1;
  --c-text: #141413;
  --c-tag: #8a4b44;
  --c-body: #442b29;
  --c-num: var(--c-tag);
  --c-code-fg: #a9583e;
  --c-code-bg: rgba(20, 20, 19, 0.06);
  --c-mark-bg: rgba(247, 214, 118, 0.50);
  --c-link: #a9583e;
  --c-cb-fg: #ffffff;
  background: var(--c-bg);
}
.style-lavender {
  --c-bg: #ece6f3;
  --c-text: #141413;
  --c-tag: #63557a;
  --c-body: #362f42;
  --c-num: var(--c-tag);
  --c-code-fg: #a9583e;
  --c-code-bg: rgba(20, 20, 19, 0.06);
  --c-mark-bg: rgba(247, 214, 118, 0.50);
  --c-link: #a9583e;
  --c-cb-fg: #ffffff;
  background: var(--c-bg);
}

/* 文本卡 S / M / L 度量 */
.card-text.size-s {
  padding: 28px;
  --t-size: 24px;
  --t-ls: -0.5px;
  --b-size: 15px;
  --h2-size: 18.72px;
  --h3-size: 16px;
}
.card-text.size-m {
  padding: 32px;
  --t-size: 32px;
  --t-ls: -0.5px;
  --b-size: 18px;
  --h2-size: 24.96px;
  --h3-size: 20.48px;
}
.card-text.size-l {
  padding: 40px;
  --t-size: 52px;
  --t-ls: -1px;
  --b-size: 20px;
  --h2-size: 40.56px;
  --h3-size: 33.28px;
}
.card-text {
  --t-weight: 600;
  --t-lh: 1.18;
  --b-lh: 1.55;
  --l-lh: 1.5;
  --blk-gap: 14px;
  --li-gap: 10px;
  --num-size: 14px;
  --num-w: 14px;
  --num-gap: 12px;
  --tag-size: 13px;
}

/* 便签卡度量 */
.card-sticky {
  padding: 28px;
  --t-size: 26px;
  --t-ls: 0px;
  --t-weight: 600;
  --t-lh: 1.4;
  --h2-size: 20.28px;
  --h3-size: 17px;
  --b-size: 16px;
  --b-lh: 1.5;
  --l-lh: 1.45;
  --blk-gap: 12px;
  --li-gap: 6px;
  --num-size: 14px;
  --num-w: 14px;
  --num-gap: 12px;
  --tag-size: 13px;
}

/* 图片卡度量 */
.card-image {
  padding: 14px;
  display: flex;
  flex-direction: column;
  --t-size: 18px;
  --t-ls: 0px;
  --t-weight: 600;
  --t-lh: 1.35;
  --h2-size: 15.5px;
  --h3-size: 15px;
  --b-size: 14px;
  --b-lh: 1.4;
  --l-lh: 1.4;
  --blk-gap: 5px;
  --li-gap: 4px;
  --num-size: 12.5px;
  --num-w: 16px;
  --num-gap: 6px;
  --tag-size: 13px;
}
.img-slot {
  position: relative;
  width: 100%;
  border-radius: 8px;
  background: #e8e0d2;
  overflow: hidden;
  display: flex;
  align-items: center;
  justify-content: center;
}
.img-slot.has-img {
  background: transparent;
}
.img-slot img {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: contain;
  display: block;
}
.img-placeholder {
  font-size: 13px;
  color: #6c6a64;
}
.img-caption {
  margin-top: 10px;
  padding: 0 6px 4px 6px;
}

/* 共享 Markdown 块样式 */
.md-tag, .md-h1, .md-h2, .md-h3, .md-p, .md-li, .md-table {
  margin-top: var(--blk-gap);
  white-space: pre-wrap;
  word-break: break-word;
}
.md-first { margin-top: 0 !important; }
.md-list-cont { margin-top: var(--li-gap) !important; }
.md-table {
  width: 100%;
  border-collapse: collapse;
  table-layout: fixed;
  font-size: clamp(13px, calc(var(--b-size) - 1.5px), 16.5px);
  line-height: 1.4;
}
.md-table th {
  padding: 2px 6px 10px 0;
  font-weight: 600;
  color: var(--c-tag);
  border-bottom: 1.25px solid color-mix(in srgb, var(--c-text) 16%, transparent);
}
.md-table th:last-child, .md-table td:last-child { padding-right: 0; }
.md-table td {
  padding: 8px 6px 8px 0;
  font-weight: 500;
  color: var(--c-body);
  border-bottom: 1px solid color-mix(in srgb, var(--c-text) 8%, transparent);
}
.md-table tbody tr:last-child td { border-bottom: none; }
.md-table .ta-l { text-align: left; }
.md-table .ta-c { text-align: center; }
.md-table .ta-r { text-align: right; }
.style-accent .md-table th {
  color: rgba(255, 255, 255, 0.90);
  border-bottom-color: rgba(255, 255, 255, 0.36);
}
.style-accent .md-table td {
  color: rgba(255, 255, 255, 0.96);
  border-bottom-color: rgba(255, 255, 255, 0.18);
}
.md-tag {
  font-size: var(--tag-size);
  font-weight: 500;
  line-height: 1.35;
  letter-spacing: 1.5px;
  color: var(--c-tag);
}
.md-h1 {
  font-size: var(--t-size);
  font-weight: var(--t-weight);
  line-height: var(--t-lh);
  letter-spacing: var(--t-ls);
  color: var(--c-text);
}
.md-h2 {
  font-size: var(--h2-size);
  font-weight: var(--t-weight);
  line-height: var(--t-lh);
  color: var(--c-text);
}
.md-h3 {
  font-size: var(--h3-size);
  font-weight: var(--t-weight);
  line-height: var(--t-lh);
  color: var(--c-text);
}
.md-p {
  font-size: var(--b-size);
  font-weight: 500;
  line-height: var(--b-lh);
  color: var(--c-body);
}
.md-li {
  display: flex;
  align-items: baseline;
  font-size: var(--b-size);
  font-weight: 500;
  line-height: var(--l-lh);
  color: var(--c-body);
}
.md-li-sub {
  padding-left: calc(var(--num-w) + var(--num-gap));
}
.md-bullet {
  width: var(--num-w);
  margin-right: var(--num-gap);
  padding-left: 2px;
  flex-shrink: 0;
  font-weight: 600;
  color: var(--c-num);
}
.md-num {
  width: var(--num-w);
  margin-right: var(--num-gap);
  flex-shrink: 0;
  font-size: var(--num-size);
  font-weight: 600;
  color: var(--c-num);
}
.md-li-body {
  flex: 1;
  min-width: 0;
}
.md-b { font-weight: 700; }
.md-i { font-style: italic; }
.md-s {
  text-decoration: line-through;
  opacity: 0.58;
}
.md-mark {
  background: var(--c-mark-bg);
  color: inherit;
  padding: 1px 4px;
  border-radius: 4px;
}
.md-link {
  color: var(--c-link);
  text-decoration: underline;
  text-decoration-thickness: 1.1px;
  text-underline-offset: 2.5px;
  text-decoration-color: color-mix(in srgb, var(--c-link) 62%, transparent);
  cursor: pointer;
}
.md-link:hover {
  text-decoration-color: var(--c-link);
}
.md-hr {
  margin-top: var(--blk-gap);
  height: 1px;
  background: color-mix(in srgb, var(--c-tag) 28%, transparent);
}
.md-check.is-checked .md-li-body {
  opacity: 0.65;
}
.md-cb {
  width: 14px;
  height: 14px;
  margin-right: var(--num-gap);
  margin-top: 0.25em;
  border-radius: 3.5px;
  border: 1.5px solid color-mix(in srgb, var(--c-tag) 65%, transparent);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  font-size: 10px;
  font-weight: 700;
  line-height: 1;
}
.md-cb.is-checked {
  background: var(--c-num);
  border-color: var(--c-num);
  color: var(--c-cb-fg);
}
.md-code {
  font-family: var(--font-mono);
  font-size: 0.90em;
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--c-code-bg);
  color: var(--c-code-fg);
}

/* 代码卡样式（与 Template::beige CodeTheme 1:1 对齐） */
.card-code {
  background: #181715;
  border-radius: 12px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.code-header {
  height: 46px;
  padding: 0 18px;
  border-bottom: 1px solid #2c2a26;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-shrink: 0;
}
.code-header-left {
  display: flex;
  align-items: baseline;
  gap: 10px;
  min-width: 0;
  overflow: hidden;
}
.code-title {
  font-size: 14px;
  font-weight: 500;
  color: #faf9f5;
  white-space: nowrap;
}
.code-file {
  font-family: var(--font-mono);
  font-size: 13px;
  color: #a09d96;
  white-space: nowrap;
}
.code-lang {
  font-size: 12px;
  color: #8e8b82;
  white-space: nowrap;
  flex-shrink: 0;
}
.code-surface {
  margin: 14px;
  padding: 16px 20px;
  border-radius: 8px;
  background: #1f1e1b;
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 2px;
  overflow: hidden;
}
.code-line {
  display: flex;
  align-items: baseline;
  font-family: var(--font-mono);
  font-size: 16px;
  line-height: 1.7;
  color: #faf9f5;
  white-space: pre;
  overflow: hidden;
}
.code-ln {
  width: 28px;
  padding-right: 10px;
  text-align: right;
  color: #8e8b82;
  flex-shrink: 0;
}
.code-src {
  flex: 1;
  min-width: 0;
  overflow: hidden;
}
.tok-kw   { color: #e8a55a; }
.tok-str  { color: #5db8a6; }
.tok-fn   { color: #e8b4a0; }
.tok-cmt  { color: #8e8b82; }
.tok-prop { color: #9bc4e2; }
.tok-num  { color: #e08e79; }
.tok-punc { color: #9a968e; }
.tok-sh-p { color: #5db8a6; }
.tok-sh-s { color: #e8a55a; }

/* 画布角落署名 */
#signature-overlay {
  position: fixed;
  z-index: 20;
  padding: 6px 10px;
  display: flex;
  pointer-events: none;
}
#signature-overlay.sig-col { flex-direction: column; align-items: flex-start; }
#signature-overlay.sig-row { flex-direction: row; align-items: center; }
#signature-overlay.sig-bl { left: calc(24px + env(safe-area-inset-left, 0px)); bottom: calc(20px + env(safe-area-inset-bottom, 0px)); }
#signature-overlay.sig-br { right: calc(24px + env(safe-area-inset-right, 0px)); bottom: calc(20px + env(safe-area-inset-bottom, 0px)); }
#signature-overlay.sig-tl { left: calc(24px + env(safe-area-inset-left, 0px)); top: calc(22px + env(safe-area-inset-top, 0px)); }
#signature-overlay.sig-tr { right: calc(24px + env(safe-area-inset-right, 0px)); top: calc(22px + env(safe-area-inset-top, 0px)); }
.sig-item {
  display: flex;
  align-items: center;
  gap: 6px;
}
.sig-icon-slot {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}
.sig-svg, .sig-custom-icon {
  display: block;
  flex-shrink: 0;
}
.sig-custom-icon {
  object-fit: contain;
  border-radius: 3px;
}
.sig-name {
  font-weight: 500;
  color: #141413;
  white-space: nowrap;
}
.sig-handle {
  color: #6c6a64;
  white-space: nowrap;
}

/* 顶部极简章节进度条（严格跟随模板色值，支持悬停提示与点击跳章） */
#chapter-progress {
  position: fixed;
  top: 0;
  left: 0;
  right: 0;
  z-index: 25;
  padding: calc(12px + env(safe-area-inset-top, 0px)) calc(24px + env(safe-area-inset-right, 0px)) 0 calc(24px + env(safe-area-inset-left, 0px));
  display: flex;
  flex-direction: column;
  gap: 7px;
  pointer-events: none;
}
.cp-tracks {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
}
.cp-seg {
  position: relative;
  appearance: none;
  border: none;
  background: transparent;
  padding: 8px 0;
  margin: -8px 0;
  cursor: pointer;
  pointer-events: auto;
  display: flex;
  align-items: center;
  min-width: 0;
}
.cp-track {
  display: block;
  width: 100%;
  height: 2px;
  border-radius: 999px;
  background: rgba(20, 20, 19, 0.09);
  overflow: hidden;
  transition: height 220ms ease;
}
.cp-seg.active .cp-track,
.cp-seg:hover .cp-track {
  height: 2.5px;
}
.cp-fill {
  display: block;
  height: 100%;
  width: 0%;
  border-radius: 999px;
  background: rgba(204, 120, 92, 0.40);
  transition: width 450ms cubic-bezier(0.25, 0.1, 0.25, 1), background-color 240ms ease;
}
.cp-seg.active .cp-fill {
  background: rgba(204, 120, 92, 0.92);
}
.cp-tip {
  position: absolute;
  top: calc(100% + 2px);
  left: 50%;
  transform: translateX(-50%) translateY(-2px);
  padding: 3px 8px;
  border-radius: 6px;
  background: rgba(255, 255, 255, 0.96);
  border: 1px solid rgba(0, 0, 0, 0.08);
  box-shadow: 0 4px 12px rgba(0, 0, 0, 0.08);
  color: #141413;
  font-size: 11px;
  font-weight: 500;
  white-space: nowrap;
  opacity: 0;
  pointer-events: none;
  transition: opacity 160ms ease, transform 160ms ease;
}
.cp-seg:hover .cp-tip {
  opacity: 1;
  transform: translateX(-50%) translateY(0);
}
.cp-tip:empty {
  display: none;
}
.cp-label {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
}
.cp-dot {
  width: 5px;
  height: 5px;
  border-radius: 999px;
  background: rgba(204, 120, 92, 0.92);
  flex-shrink: 0;
}
#cp-title {
  font-size: 12px;
  font-weight: 500;
  color: #6c6a64;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

/* 底部悬浮播放控制栏（与 play_hud.rs 1:1 对齐） */
#hud-wrap {
  position: fixed;
  left: 0;
  right: 0;
  bottom: 0;
  height: 90px;
  z-index: 30;
  pointer-events: none;
  opacity: 0;
}
#hud-bar {
  position: absolute;
  left: 50%;
  bottom: calc(22px + env(safe-area-inset-bottom, 0px));
  transform: translateX(-50%);
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 4px;
  border-radius: 11px;
  background: rgba(255, 255, 255, 0.96);
  border: 1px solid rgba(20, 20, 19, 0.10);
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.06), 0 8px 24px rgba(0, 0, 0, 0.10);
  pointer-events: auto;
  backdrop-filter: blur(12px);
  -webkit-backdrop-filter: blur(12px);
}
@media (max-width: 600px) {
  #hud-bar {
    bottom: calc(16px + env(safe-area-inset-bottom, 0px));
    max-width: calc(100vw - 24px);
  }
  #hud-dots { display: none; }
  #hud-zoom { display: none; }
  .hud-btn { width: 38px; height: 38px; }
}
.hud-btn {
  width: 32px;
  height: 32px;
  border: none;
  border-radius: 7px;
  background: transparent;
  color: #1d1d1f;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  padding: 0;
  outline: none;
  transition: background-color 0.12s ease, opacity 0.12s ease, color 0.12s ease;
}
.hud-btn:hover:not(:disabled) {
  background: rgba(20, 20, 19, 0.06);
}
.hud-btn:disabled {
  opacity: 0.3;
  cursor: default;
}
.hud-btn.active {
  background: rgba(20, 20, 19, 0.10);
  color: var(--ui-accent);
}
#hud-dots {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 0 6px;
}
.hud-dot {
  height: 5px;
  border-radius: 999px;
  transition: width 0.2s ease, background-color 0.2s ease;
}
#hud-counter {
  padding: 0 6px;
  font-family: var(--font-mono);
  font-size: 12px;
  font-weight: 500;
  white-space: nowrap;
}
#hud-cur { color: #1d1d1f; }
#hud-total { color: #8e8e93; }
.hud-sep {
  width: 1px;
  height: 16px;
  margin: 0 3px;
  background: rgba(20, 20, 19, 0.10);
}
#hud-zoom {
  position: absolute;
  right: 20px;
  bottom: 26px;
  padding: 4px 8px;
  border-radius: 6px;
  font-family: var(--font-mono);
  font-size: 11px;
  color: #6e6e73;
  cursor: pointer;
  pointer-events: auto;
  transition: background-color 0.12s ease, color 0.12s ease;
}
#hud-zoom:hover {
  background: rgba(20, 20, 19, 0.06);
  color: #1d1d1f;
}
#empty-hint {
  position: fixed;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 16px;
  color: #6c6a64;
}

/* 深色模式覆盖（与 Template::beige_dark & UiTheme::Dark 1:1 对齐） */
html[data-theme="dark"], html[data-theme="dark"] body {
  background: #171614;
  color: #f5f3ee;
}
html[data-theme="dark"] {
  --canvas-bg: #171614;
  --highlight: #d98468;
  --edge-pending: #49453e;
  --ghost-outline: #8e8a81;
  --label-border: #3a3731;
  --frame-border: #534e46;
  --frame-fill: rgba(45, 42, 37, 0.42);
  --frame-label: #d6d2c9;
  --shape-stroke: #d98468;
}
html[data-theme="dark"] #dot-grid {
  background-image: radial-gradient(circle, rgba(250, 249, 245, 0.14) 1.25px, transparent 1.35px);
}
html[data-theme="dark"] .style-default {
  --c-bg: #22211e;
  --c-border: #36342f;
  --c-text: #f5f3ee;
  --c-tag: #9e9a90;
  --c-body: #d4d0c7;
  --c-num: var(--c-tag);
  --c-code-fg: #e8a55a;
  --c-code-bg: rgba(255, 255, 255, 0.12);
  --c-mark-bg: rgba(232, 165, 90, 0.28);
  --c-link: #9bc4e2;
  --c-cb-fg: #171614;
  background: var(--c-bg);
  border: 1px solid var(--c-border);
}
html[data-theme="dark"] .style-soft {
  --c-bg: #2b2722;
  --c-border: #3c3730;
  --c-text: #f5f3ee;
  --c-tag: #a7a093;
  --c-body: #d6d1c6;
  --c-num: var(--c-tag);
  --c-code-fg: #e8a55a;
  --c-code-bg: rgba(255, 255, 255, 0.12);
  --c-mark-bg: rgba(232, 165, 90, 0.28);
  --c-link: #9bc4e2;
  --c-cb-fg: #171614;
  background: var(--c-bg);
  border: 1px solid var(--c-border);
}
html[data-theme="dark"] .style-dark {
  --c-bg: #ede8de;
  --c-text: #141413;
  --c-tag: #6c6a64;
  --c-body: #3d3d3a;
  --c-num: var(--c-tag);
  --c-code-fg: #a9583e;
  --c-code-bg: rgba(20, 20, 19, 0.08);
  --c-mark-bg: rgba(247, 214, 118, 0.50);
  --c-link: #a9583e;
  --c-cb-fg: #ffffff;
  background: var(--c-bg);
}
html[data-theme="dark"] .style-sticky {
  --c-bg: #3b321f;
  --c-border: #52462b;
  --c-text: #f7e7c4;
  --c-tag: #c7ae7e;
  --c-body: #eee0c2;
  --c-num: var(--c-tag);
  --c-code-fg: #e8a55a;
  --c-code-bg: rgba(255, 255, 255, 0.12);
  --c-mark-bg: rgba(232, 165, 90, 0.28);
  --c-link: #9bc4e2;
  --c-cb-fg: #171614;
  background: var(--c-bg);
  border: 1px solid var(--c-border);
}
html[data-theme="dark"] .style-sage {
  --c-bg: #1f2c23;
  --c-border: #314437;
  --c-text: #e4f0e6;
  --c-tag: #90b597;
  --c-body: #c4d8c8;
  --c-num: var(--c-tag);
  --c-code-fg: #e8a55a;
  --c-code-bg: rgba(255, 255, 255, 0.12);
  --c-mark-bg: rgba(232, 165, 90, 0.28);
  --c-link: #9bc4e2;
  --c-cb-fg: #171614;
  background: var(--c-bg);
  border: 1px solid var(--c-border);
}
html[data-theme="dark"] .style-sky {
  --c-bg: #1e2934;
  --c-border: #304050;
  --c-text: #e3edf7;
  --c-tag: #8ab0ce;
  --c-body: #c0d3e4;
  --c-num: var(--c-tag);
  --c-code-fg: #e8a55a;
  --c-code-bg: rgba(255, 255, 255, 0.12);
  --c-mark-bg: rgba(232, 165, 90, 0.28);
  --c-link: #9bc4e2;
  --c-cb-fg: #171614;
  background: var(--c-bg);
  border: 1px solid var(--c-border);
}
html[data-theme="dark"] .style-rose {
  --c-bg: #342222;
  --c-border: #4c3333;
  --c-text: #f7e5e3;
  --c-tag: #d18f88;
  --c-body: #e2c4c0;
  --c-num: var(--c-tag);
  --c-code-fg: #e8a55a;
  --c-code-bg: rgba(255, 255, 255, 0.12);
  --c-mark-bg: rgba(232, 165, 90, 0.28);
  --c-link: #9bc4e2;
  --c-cb-fg: #171614;
  background: var(--c-bg);
  border: 1px solid var(--c-border);
}
html[data-theme="dark"] .style-lavender {
  --c-bg: #282234;
  --c-border: #3d344e;
  --c-text: #efe9f8;
  --c-tag: #ac9bcc;
  --c-body: #d1c7e3;
  --c-num: var(--c-tag);
  --c-code-fg: #e8a55a;
  --c-code-bg: rgba(255, 255, 255, 0.12);
  --c-mark-bg: rgba(232, 165, 90, 0.28);
  --c-link: #9bc4e2;
  --c-cb-fg: #171614;
  background: var(--c-bg);
  border: 1px solid var(--c-border);
}
html[data-theme="dark"] .img-slot:not(.has-img) { background: #2b2924; }
html[data-theme="dark"] .img-placeholder { background: #2b2924; color: #9e9a90; }
html[data-theme="dark"] .card-code {
  background: #1f1e1b;
  border: 1px solid #33312c;
}
html[data-theme="dark"] .code-header { border-bottom-color: #33312c; }
html[data-theme="dark"] .code-surface { background: #131210; }
html[data-theme="dark"] .sig-name { color: #f5f3ee; }
html[data-theme="dark"] .sig-handle { color: #9e9a90; }
html[data-theme="dark"] .cp-track { background: rgba(250, 249, 245, 0.12); }
html[data-theme="dark"] .cp-fill { background: rgba(217, 132, 104, 0.44); }
html[data-theme="dark"] .cp-seg.active .cp-fill { background: rgba(217, 132, 104, 0.94); }
html[data-theme="dark"] .cp-dot { background: rgba(217, 132, 104, 0.94); }
html[data-theme="dark"] #cp-title { color: #9b968d; }
html[data-theme="dark"] .cp-tip {
  background: rgba(38, 38, 41, 0.96);
  border-color: rgba(255, 255, 255, 0.12);
  box-shadow: 0 6px 18px rgba(0, 0, 0, 0.36);
  color: #f5f3ee;
}
html[data-theme="dark"] #hud-bar {
  background: rgba(38, 38, 41, 0.96);
  border-color: rgba(255, 255, 255, 0.12);
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.30), 0 8px 24px rgba(0, 0, 0, 0.42);
}
html[data-theme="dark"] .hud-btn { color: #f5f5f7; }
html[data-theme="dark"] .hud-btn:hover:not(:disabled) { background: rgba(255, 255, 255, 0.08); }
html[data-theme="dark"] .hud-btn.active { background: rgba(255, 255, 255, 0.14); }
html[data-theme="dark"] #hud-cur { color: #f5f5f7; }
html[data-theme="dark"] #hud-total { color: #8e8e93; }
html[data-theme="dark"] .hud-sep { background: rgba(255, 255, 255, 0.10); }
html[data-theme="dark"] #hud-zoom { color: #aeaeb2; }
html[data-theme="dark"] #hud-zoom:hover { background: rgba(255, 255, 255, 0.08); color: #f5f5f7; }
html[data-theme="dark"] #empty-hint { color: #9e9a90; }
"##;

const PLAYER_JS: &str = r##"
(function () {
  'use strict';
  const DATA = window.__TELLUMA_DATA__;
  if (!DATA) return;

  // --- 智能明暗主题引擎（系统偏好 / 同源宿主自动跟随 / 跨源 postMessage & ?theme= / HUD 手动切换） ---
  let isDark = document.documentElement.dataset.theme === 'dark';
  let manualTheme = null; // null | 'light' | 'dark'
  let themeRenderHook = null;

  function parseThemeVal(v) {
    if (typeof v !== 'string') return null;
    const s = v.trim().toLowerCase();
    if (s === 'dark' || s === 'light' || s === 'auto') return s;
    return null;
  }

  function detectUrlTheme() {
    try {
      const p = parseThemeVal(new URLSearchParams(location.search).get('theme'));
      return (p === 'dark' || p === 'light') ? p : null;
    } catch (_e) {
      return null;
    }
  }

  function detectParentTheme() {
    if (!window.parent || window.parent === window) return null;
    try {
      const doc = window.parent.document;
      const els = [doc.documentElement, doc.body];
      for (const el of els) {
        if (!el) continue;
        const attr = (
          el.getAttribute('data-theme') ||
          el.getAttribute('data-color-mode') ||
          el.getAttribute('data-bs-theme') ||
          el.getAttribute('data-mode') ||
          ''
        ).toLowerCase();
        if (attr.includes('dark')) return 'dark';
        if (attr.includes('light')) return 'light';
        if (el.classList) {
          if (el.classList.contains('dark') || el.classList.contains('theme-dark') || el.classList.contains('dark-mode')) return 'dark';
          if (el.classList.contains('light') || el.classList.contains('theme-light') || el.classList.contains('light-mode')) return 'light';
        }
      }
      if (doc.documentElement) {
        const cs = (window.parent.getComputedStyle(doc.documentElement).colorScheme || '').trim().toLowerCase();
        if (cs === 'dark' || cs === 'light') return cs;
      }
    } catch (_e) {
      // 跨源 iframe 无法读取 parent DOM，安全回退到 ?theme= / postMessage / prefers-color-scheme
    }
    return null;
  }

  function resolveAutoTheme() {
    const urlT = detectUrlTheme();
    if (urlT) return urlT;
    const parentT = detectParentTheme();
    if (parentT) return parentT;
    if (DATA.default_theme === 'dark' || DATA.default_theme === 'light') return DATA.default_theme;
    if (window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches) return 'dark';
    return 'light';
  }

  const hudThemeBtn = document.getElementById('hud-theme');
  const themeSunIco = document.getElementById('theme-sun-ico');
  const themeMoonIco = document.getElementById('theme-moon-ico');

  function applyTheme(dark) {
    isDark = Boolean(dark);
    document.documentElement.dataset.theme = isDark ? 'dark' : 'light';
    if (themeSunIco && themeMoonIco) {
      themeSunIco.style.display = isDark ? 'block' : 'none';
      themeMoonIco.style.display = isDark ? 'none' : 'block';
    }
    if (themeRenderHook) themeRenderHook();
  }

  applyTheme(resolveAutoTheme() === 'dark');

  if (hudThemeBtn) {
    hudThemeBtn.addEventListener('click', (ev) => {
      ev.currentTarget.blur();
      manualTheme = isDark ? 'light' : 'dark';
      applyTheme(manualTheme === 'dark');
    });
  }

  // 1. 监听系统 prefers-color-scheme 变化
  const colorSchemeMql = window.matchMedia ? window.matchMedia('(prefers-color-scheme: dark)') : null;
  if (colorSchemeMql) {
    const onSysChange = () => {
      if (manualTheme === null) applyTheme(resolveAutoTheme() === 'dark');
    };
    if (colorSchemeMql.addEventListener) colorSchemeMql.addEventListener('change', onSysChange);
    else if (colorSchemeMql.addListener) colorSchemeMql.addListener(onSysChange);
  }

  // 2. 同源 iframe：自动监听宿主页面 class / data-theme 切换
  if (window.parent && window.parent !== window && typeof MutationObserver !== 'undefined') {
    try {
      const pDoc = window.parent.document;
      const syncFromParent = () => {
        const pt = detectParentTheme();
        if (pt) {
          manualTheme = null;
          applyTheme(pt === 'dark');
        }
      };
      const obs = new MutationObserver(syncFromParent);
      const opts = { attributes: true, attributeFilter: ['class', 'data-theme', 'data-color-mode', 'data-bs-theme', 'data-mode', 'style'] };
      if (pDoc.documentElement) obs.observe(pDoc.documentElement, opts);
      if (pDoc.body) obs.observe(pDoc.body, opts);
    } catch (_e) {}
  }

  // 3. 跨源 iframe：支持宿主通过 postMessage({ type: 'telluma-theme', theme: 'dark'|'light'|'auto' }) 实时同步
  window.addEventListener('message', (ev) => {
    const msg = ev && ev.data;
    if (!msg || typeof msg !== 'object') return;
    if (msg.type && msg.type !== 'telluma-theme') return;
    const t = parseThemeVal(msg.theme);
    if (!t) return;
    if (t === 'auto') {
      manualTheme = null;
      applyTheme(resolveAutoTheme() === 'dark');
    } else {
      manualTheme = t;
      applyTheme(t === 'dark');
    }
  });

  const MIN_ZOOM = 0.1;
  const MAX_ZOOM = 3.0;
  const BASE_DOT_SPACING = 28.0;
  const DOT_FADE_MIN = 0.20;
  const DOT_FADE_MAX = 0.40;
  const GHOST_NODE_OPACITY = 0.16;
  const GHOST_EDGE_ARROW_OPACITY = 0.45;
  const GHOST_EDGE_LABEL_OPACITY = 0.18;

  const MOTION = {
    cameraPlay: 1.25,
    stepStagger: 0.0,
    nodeFade: 0.50,
    nodeFadeDelay: 0.58,
    nodeScale: 0.60,
    nodeScaleDelay: 0.58,
    edgeDraw: 0.72,
    edgeDrawDelay: 0.22,
    edgeArrowFade: 0.22,
    edgeArrowDelay: 0.84,
    edgeLabelFade: 0.32,
    edgeLabelDelay: 0.68,
    freeFade: 0.48,
    freeFadeDelay: 0.46,
    hudFade: 0.30,
    hudInitialShow: 0.0,
    fHoldThreshold: 0.45,
    highlightFade: 0.40,
    ghostFadeDelay: 0.20,
    ghostFade: 0.38,
    ghostHide: 0.24
  };

  function makeBezier(x1, y1, x2, y2) {
    function comp(u, p1, p2) {
      const inv = 1 - u;
      return 3 * inv * inv * u * p1 + 3 * inv * u * u * p2 + u * u * u;
    }
    function deriv(u, p1, p2) {
      const inv = 1 - u;
      return 3 * inv * inv * p1 + 6 * inv * u * (p2 - p1) + 3 * u * u * (1 - p2);
    }
    return function (t) {
      if (t <= 0) return 0;
      if (t >= 1) return 1;
      let u = t;
      for (let i = 0; i < 6; i++) {
        const err = comp(u, x1, x2) - t;
        if (Math.abs(err) < 1e-6) return comp(u, y1, y2);
        const d = deriv(u, x1, x2);
        if (Math.abs(d) < 1e-6) break;
        u = Math.max(0, Math.min(1, u - err / d));
      }
      let lo = 0, hi = 1;
      for (let i = 0; i < 16; i++) {
        const mid = (lo + hi) * 0.5;
        const x = comp(mid, x1, x2);
        if (Math.abs(x - t) < 1e-6) { u = mid; break; }
        if (x < t) lo = mid; else hi = mid;
        u = mid;
      }
      return comp(u, y1, y2);
    };
  }

  const EASE_CAMERA = makeBezier(0.45, 0.0, 0.15, 1.0);
  const EASE_STD = makeBezier(0.25, 0.1, 0.25, 1.0);
  const EASE_SPRING = makeBezier(0.2, 0.8, 0.2, 1.0);
  const EASE_EDGE = makeBezier(0.4, 0.0, 0.2, 1.0);

  function clamp(v, lo, hi) { return Math.max(lo, Math.min(hi, v)); }
  function nowSecs() { return performance.now() / 1000.0; }

  const stageEl = document.getElementById('stage');
  const dotGridEl = document.getElementById('dot-grid');
  const worldEl = document.getElementById('world');
  const framesLayer = document.getElementById('frames-layer');
  const edgesSvg = document.getElementById('edges-svg');
  const edgeLabelsLayer = document.getElementById('edge-labels-layer');
  const nodesLayer = document.getElementById('nodes-layer');
  const fgFreesLayer = document.getElementById('fg-frees-layer');
  const hudWrap = document.getElementById('hud-wrap');
  const hudBar = document.getElementById('hud-bar');
  const hudPrevBtn = document.getElementById('hud-prev');
  const hudNextBtn = document.getElementById('hud-next');
  const hudDotsEl = document.getElementById('hud-dots');
  const hudCurEl = document.getElementById('hud-cur');
  const hudTotalEl = document.getElementById('hud-total');
  const hudOverviewBtn = document.getElementById('hud-overview');
  const hudFsBtn = document.getElementById('hud-fullscreen');
  const fsEnterIco = document.getElementById('fs-enter-ico');
  const fsExitIco = document.getElementById('fs-exit-ico');
  const hudZoomEl = document.getElementById('hud-zoom');
  const emptyHintEl = document.getElementById('empty-hint');

  if (!DATA.steps || DATA.steps.length === 0) {
    emptyHintEl.style.display = 'flex';
    hudWrap.style.display = 'none';
    return;
  }

  // 索引节点步骤 rank
  const nodeMap = new Map();
  const rankMap = new Map();
  DATA.nodes.forEach((n) => nodeMap.set(n.id, n));
  DATA.steps.forEach((group, stepIdx) => {
    group.forEach((nid) => {
      if (!rankMap.has(nid)) rankMap.set(nid, stepIdx);
    });
  });

  // =========================================================================
  // 1. 构建 DOM 元素
  // =========================================================================
  const nodeEls = new Map();
  const nodePeekEls = new Map();
  const nodeGhostEls = new Map();
  const nodeRects = new Map();

  for (const n of DATA.nodes) {
    const el = document.createElement('div');
    el.className = 'card-node';
    el.dataset.id = n.id;
    el.style.left = n.x + 'px';
    el.style.top = n.y + 'px';
    el.style.width = n.w + 'px';
    if (n.min_h > 0) el.style.minHeight = n.min_h + 'px';
    el.style.setProperty('--card-radius', n.radius + 'px');
    el.style.borderRadius = n.radius + 'px';
    el.innerHTML = n.html;

    const peekRing = document.createElement('div');
    peekRing.className = 'card-peek-ring';
    el.appendChild(peekRing);

    const ghostRing = document.createElement('div');
    ghostRing.className = 'card-ghost-ring';
    el.appendChild(ghostRing);

    el.addEventListener('click', (ev) => {
      if (ev.target && ev.target.closest && ev.target.closest('a.md-link')) {
        ev.stopPropagation();
        if (performance.now() < suppressClickUntil) ev.preventDefault();
        return;
      }
      ev.stopPropagation();
      handleClickNode(n.id);
    });

    nodesLayer.appendChild(el);
    nodeEls.set(n.id, el);
    nodePeekEls.set(n.id, peekRing);
    nodeGhostEls.set(n.id, ghostRing);
    nodeRects.set(n.id, { x: n.x, y: n.y, w: n.w, h: Math.max(n.min_h, 1) });
  }

  const freeEls = new Map();
  const freeRects = new Map();
  const SVG_NS = 'http://www.w3.org/2000/svg';

  for (const f of DATA.frees) {
    if (f.kind === 'frame') {
      const el = document.createElement('div');
      el.className = 'free-frame';
      el.style.left = f.x + 'px';
      el.style.top = f.y + 'px';
      el.style.width = f.w + 'px';
      el.style.height = f.h + 'px';
      if (f.text && f.text.trim().length > 0) {
        const pill = document.createElement('div');
        pill.className = 'free-frame-pill';
        pill.textContent = f.text;
        el.appendChild(pill);
      }
      framesLayer.appendChild(el);
      freeEls.set(f.id, el);
      freeRects.set(f.id, { x: f.x, y: f.y, w: f.w, h: f.h });
    } else if (f.kind === 'label') {
      const el = document.createElement('div');
      el.className = 'free-label';
      el.style.left = f.x + 'px';
      el.style.top = f.y + 'px';
      el.textContent = f.text;
      fgFreesLayer.appendChild(el);
      freeEls.set(f.id, el);
      freeRects.set(f.id, { x: f.x, y: f.y, w: f.w, h: f.h });
    } else if (f.kind === 'ellipse') {
      const svg = document.createElementNS(SVG_NS, 'svg');
      svg.setAttribute('class', 'free-ellipse');
      svg.style.left = f.x + 'px';
      svg.style.top = f.y + 'px';
      svg.setAttribute('width', String(f.w));
      svg.setAttribute('height', String(f.h));
      svg.setAttribute('viewBox', `0 0 ${f.w} ${f.h}`);
      const ell = document.createElementNS(SVG_NS, 'ellipse');
      ell.setAttribute('cx', String(f.w * 0.5));
      ell.setAttribute('cy', String(f.h * 0.5));
      ell.setAttribute('rx', String(Math.max(0.5, f.w * 0.5 - 1.5)));
      ell.setAttribute('ry', String(Math.max(0.5, f.h * 0.5 - 1.5)));
      ell.setAttribute('fill', 'none');
      ell.setAttribute('stroke', 'var(--shape-stroke)');
      ell.setAttribute('stroke-width', '3');
      svg.appendChild(ell);
      fgFreesLayer.appendChild(svg);
      freeEls.set(f.id, svg);
      freeRects.set(f.id, { x: f.x, y: f.y, w: f.w, h: f.h });
    }
  }

  const edgeDom = new Map();
  for (const e of DATA.edges) {
    const path = document.createElementNS(SVG_NS, 'path');
    path.setAttribute('fill', 'none');
    path.setAttribute('stroke-width', '2.5');
    path.setAttribute('stroke-linecap', 'round');
    edgesSvg.appendChild(path);

    const arrow = document.createElementNS(SVG_NS, 'polygon');
    edgesSvg.appendChild(arrow);

    let labelEl = null;
    if (e.label && e.label.length > 0) {
      labelEl = document.createElement('div');
      labelEl.className = 'edge-label';
      labelEl.textContent = e.label;
      edgeLabelsLayer.appendChild(labelEl);
    }
    edgeDom.set(e.id, { path, arrow, labelEl });
  }

  // 构建 HUD 进度圆点
  const hudDotEls = [];
  for (let i = 0; i < DATA.steps.length; i++) {
    const dot = document.createElement('div');
    dot.className = 'hud-dot';
    hudDotsEl.appendChild(dot);
    hudDotEls.push(dot);
  }
  hudTotalEl.textContent = ' / ' + String(DATA.steps.length).padStart(2, '0');

  // =========================================================================
  // 2. 连线几何（与 engine/geometry.rs 完全同算法）
  // =========================================================================
  const SIDE_NORMAL = {
    top:    { x:  0, y: -1 },
    right:  { x:  1, y:  0 },
    bottom: { x:  0, y:  1 },
    left:   { x: -1, y:  0 }
  };
  const SIDE_TANGENT = {
    top:    { x: 1, y: 0 },
    bottom: { x: 1, y: 0 },
    left:   { x: 0, y: 1 },
    right:  { x: 0, y: 1 }
  };
  function anchorPoint(side, r, t) {
    if (side === 'top') return { x: r.x + r.w * t, y: r.y };
    if (side === 'bottom') return { x: r.x + r.w * t, y: r.y + r.h };
    if (side === 'left') return { x: r.x, y: r.y + r.h * t };
    return { x: r.x + r.w, y: r.y + r.h * t };
  }
  function rectsIntersect(a, b) {
    return a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y;
  }
  function isSideBlocked(ownerId, ownerGid, rect, side, otherId, otherGid, nodeGroupMap) {
    const PROBE = 84.0, GAP = 2.0;
    let probe;
    if (side === 'bottom') probe = { x: rect.x + rect.w * 0.1, y: rect.y + rect.h + GAP, w: rect.w * 0.8, h: PROBE };
    else if (side === 'top') probe = { x: rect.x + rect.w * 0.1, y: rect.y - GAP - PROBE, w: rect.w * 0.8, h: PROBE };
    else if (side === 'right') probe = { x: rect.x + rect.w + GAP, y: rect.y + rect.h * 0.1, w: PROBE, h: rect.h * 0.8 };
    else probe = { x: rect.x - GAP - PROBE, y: rect.y + rect.h * 0.1, w: PROBE, h: rect.h * 0.8 };
    for (const [id, other] of nodeRects.entries()) {
      if (id === ownerId || id === otherId) continue;
      const gid = nodeGroupMap.get(id) || null;
      if ((ownerGid && gid === ownerGid) || (otherGid && gid === otherGid)) continue;
      if (rectsIntersect(probe, other)) return true;
    }
    return false;
  }
  function orthoAlts(primary, dx, dy) {
    if (primary === 'top' || primary === 'bottom') return dx >= 0 ? ['right', 'left'] : ['left', 'right'];
    return dy >= 0 ? ['bottom', 'top'] : ['top', 'bottom'];
  }
  function resolveSides(fromId, fromGid, a, toId, toGid, b, fromPref, toPref, nodeGroupMap) {
    const dx = (b.x + b.w * 0.5) - (a.x + a.w * 0.5);
    const dy = (b.y + b.h * 0.5) - (a.y + a.h * 0.5);
    const horiz = Math.abs(dx) / Math.max(a.w + b.w, 1) >= Math.abs(dy) / Math.max(a.h + b.h, 1);
    let af, at;
    if (horiz) {
      if (dx >= 0) { af = 'right'; at = 'left'; } else { af = 'left'; at = 'right'; }
    } else {
      if (dy >= 0) { af = 'bottom'; at = 'top'; } else { af = 'top'; at = 'bottom'; }
    }
    if (fromPref === 'auto' && isSideBlocked(fromId, fromGid, a, af, toId, toGid, nodeGroupMap)) {
      for (const alt of orthoAlts(af, dx, dy)) {
        if (!isSideBlocked(fromId, fromGid, a, alt, toId, toGid, nodeGroupMap)) { af = alt; break; }
      }
    }
    if (toPref === 'auto' && isSideBlocked(toId, toGid, b, at, fromId, fromGid, nodeGroupMap)) {
      for (const alt of orthoAlts(at, -dx, -dy)) {
        if (!isSideBlocked(toId, toGid, b, alt, fromId, fromGid, nodeGroupMap)) { at = alt; break; }
      }
    }
    return [fromPref === 'auto' ? af : fromPref, toPref === 'auto' ? at : toPref];
  }
  function sidePolarAngle(side, origin, target) {
    const vx = target.x - origin.x;
    const vy = target.y - origin.y;
    const n = SIDE_NORMAL[side];
    const u = SIDE_TANGENT[side];
    return Math.atan2(vx * u.x + vy * u.y, vx * n.x + vy * n.y);
  }
  function evalCubic(p0, p1, p2, p3, t) {
    const inv = 1 - t;
    const inv2 = inv * inv;
    const t2 = t * t;
    const w0 = inv2 * inv, w1 = 3 * inv2 * t, w2 = 3 * inv * t2, w3 = t2 * t;
    return {
      x: w0 * p0.x + w1 * p1.x + w2 * p2.x + w3 * p3.x,
      y: w0 * p0.y + w1 * p1.y + w2 * p2.y + w3 * p3.y
    };
  }

  let edgeGeos = new Map();
  let freeNearestMap = new Map();

  function recomputeGeometry() {
    // 1. 读取实际 DOM 卡片与标签尺寸（无缩放世界坐标）
    for (const n of DATA.nodes) {
      const el = nodeEls.get(n.id);
      const w = el.offsetWidth || n.w;
      const h = Math.max(el.offsetHeight || n.min_h || 1, n.min_h || 1);
      nodeRects.set(n.id, { x: n.x, y: n.y, w, h });
    }
    for (const f of DATA.frees) {
      if (f.kind === 'label') {
        const el = freeEls.get(f.id);
        freeRects.set(f.id, {
          x: f.x,
          y: f.y,
          w: el.offsetWidth || f.w,
          h: el.offsetHeight || f.h
        });
      }
    }

    // 2. 计算自由元素最近节点映射
    freeNearestMap.clear();
    for (const f of DATA.frees) {
      const fr = freeRects.get(f.id);
      const fcx = fr.x + fr.w * 0.5, fcy = fr.y + fr.h * 0.5;
      let bestId = null, bestDist = Infinity;
      for (const n of DATA.nodes) {
        const nr = nodeRects.get(n.id);
        const d = Math.hypot(fcx - (nr.x + nr.w * 0.5), fcy - (nr.y + nr.h * 0.5));
        if (d < bestDist) { bestDist = d; bestId = n.id; }
      }
      if (bestId) freeNearestMap.set(f.id, bestId);
    }

    // 3. 解析所有连线端口、弧长与 SVG 路径（锁定组对外连线锚定到整组外框）
    const nodeGroupMap = new Map();
    const groupBounds = new Map();
    function expandGroupRect(gid, r) {
      if (!gid || !r) return;
      const cur = groupBounds.get(gid);
      if (!cur) {
        groupBounds.set(gid, { x: r.x, y: r.y, w: r.w, h: r.h });
      } else {
        const minX = Math.min(cur.x, r.x);
        const minY = Math.min(cur.y, r.y);
        const maxX = Math.max(cur.x + cur.w, r.x + r.w);
        const maxY = Math.max(cur.y + cur.h, r.y + r.h);
        groupBounds.set(gid, { x: minX, y: minY, w: maxX - minX, h: maxY - minY });
      }
    }
    for (const n of DATA.nodes) {
      if (n.group_id) {
        nodeGroupMap.set(n.id, n.group_id);
        expandGroupRect(n.group_id, nodeRects.get(n.id));
      }
    }
    for (const f of DATA.frees) {
      if (f.group_id) expandGroupRect(f.group_id, freeRects.get(f.id));
    }

    const resolved = [];
    DATA.edges.forEach((edge, edgeIndex) => {
      const rawA = nodeRects.get(edge.from);
      const rawB = nodeRects.get(edge.to);
      if (!rawA || !rawB) return;
      const fromGid = nodeGroupMap.get(edge.from) || null;
      const toGid = nodeGroupMap.get(edge.to) || null;
      const sameGroup = Boolean(fromGid && fromGid === toGid);
      const a = (!sameGroup && fromGid && groupBounds.get(fromGid)) || rawA;
      const b = (!sameGroup && toGid && groupBounds.get(toGid)) || rawB;
      const fromKey = (!sameGroup && fromGid) ? ('g:' + fromGid) : ('n:' + edge.from);
      const toKey = (!sameGroup && toGid) ? ('g:' + toGid) : ('n:' + edge.to);
      const [fromSide, toSide] = resolveSides(
        edge.from, sameGroup ? null : fromGid, a,
        edge.to, sameGroup ? null : toGid, b,
        edge.from_side, edge.to_side, nodeGroupMap
      );
      resolved.push({ edgeIndex, edge, a, b, fromKey, toKey, fromSide, toSide });
    });

    const sideGroups = new Map();
    function pushSlot(key, item) {
      let arr = sideGroups.get(key);
      if (!arr) { arr = []; sideGroups.set(key, arr); }
      arr.push(item);
    }
    resolved.forEach((r, idx) => {
      const pa = anchorPoint(r.fromSide, r.a, 0.5);
      const pb = anchorPoint(r.toSide, r.b, 0.5);
      pushSlot(r.fromKey + '|' + r.fromSide, {
        idx, isTo: false, sortCoord: sidePolarAngle(r.fromSide, pa, pb), edgeIndex: r.edgeIndex
      });
      pushSlot(r.toKey + '|' + r.toSide, {
        idx, isTo: true, sortCoord: sidePolarAngle(r.toSide, pb, pa), edgeIndex: r.edgeIndex
      });
    });

    const fromRatios = new Array(resolved.length).fill(0.5);
    const toRatios = new Array(resolved.length).fill(0.5);
    for (const slots of sideGroups.values()) {
      slots.sort((a, b) => (a.sortCoord - b.sortCoord) || (a.edgeIndex - b.edgeIndex) || (Number(a.isTo) - Number(b.isTo)));
      const m = slots.length;
      slots.forEach((slot, j) => {
        const t = m === 1 ? 0.5 : 0.25 + 0.5 * j / (m - 1);
        if (slot.isTo) toRatios[slot.idx] = t; else fromRatios[slot.idx] = t;
      });
    }

    let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
    function expandBounds(x, y) {
      if (x < minX) minX = x;
      if (y < minY) minY = y;
      if (x > maxX) maxX = x;
      if (y > maxY) maxY = y;
    }

    edgeGeos.clear();
    resolved.forEach((r, idx) => {
      const a = r.a;
      const b = r.b;
      const p = anchorPoint(r.fromSide, a, fromRatios[idx]);
      const q = anchorPoint(r.toSide, b, toRatios[idx]);
      const np = SIDE_NORMAL[r.fromSide];
      const nq = SIDE_NORMAL[r.toSide];

      const start = { x: p.x + np.x * 10, y: p.y + np.y * 10 };
      const tip = { x: q.x + nq.x * 8, y: q.y + nq.y * 8 };
      const notch = { x: tip.x + nq.x * 11, y: tip.y + nq.y * 11 };
      const end = notch;
      const dist = Math.hypot(end.x - start.x, end.y - start.y);
      const k = Math.max(dist * 0.42, 70);
      const ctrl1 = { x: start.x + np.x * k, y: start.y + np.y * k };
      const ctrl2 = { x: end.x + nq.x * k, y: end.y + nq.y * k };

      const baseCenter = { x: tip.x + nq.x * 15, y: tip.y + nq.y * 15 };
      const perp = { x: -nq.y, y: nq.x };
      const arrow = [
        tip,
        { x: baseCenter.x + perp.x * 5.8, y: baseCenter.y + perp.y * 5.8 },
        notch,
        { x: baseCenter.x - perp.x * 5.8, y: baseCenter.y - perp.y * 5.8 }
      ];

      let totalLen = 0;
      let prevPt = start;
      for (let i = 1; i <= 40; i++) {
        const pt = evalCubic(start, ctrl1, ctrl2, end, i / 40);
        totalLen += Math.hypot(pt.x - prevPt.x, pt.y - prevPt.y);
        expandBounds(pt.x, pt.y);
        prevPt = pt;
      }
      expandBounds(start.x, start.y);
      for (const av of arrow) expandBounds(av.x, av.y);

      const labelCenter = evalCubic(start, ctrl1, ctrl2, end, 0.5);
      const d = `M ${start.x.toFixed(2)} ${start.y.toFixed(2)} C ${ctrl1.x.toFixed(2)} ${ctrl1.y.toFixed(2)}, ${ctrl2.x.toFixed(2)} ${ctrl2.y.toFixed(2)}, ${end.x.toFixed(2)} ${end.y.toFixed(2)}`;
      const dom = edgeDom.get(r.edge.id);
      dom.path.setAttribute('d', d);
      dom.arrow.setAttribute('points', arrow.map((pt) => `${pt.x.toFixed(2)},${pt.y.toFixed(2)}`).join(' '));
      if (dom.labelEl) {
        dom.labelEl.style.left = labelCenter.x.toFixed(2) + 'px';
        dom.labelEl.style.top = labelCenter.y.toFixed(2) + 'px';
      }
      const exactLen = typeof dom.path.getTotalLength === 'function' ? dom.path.getTotalLength() : totalLen;
      edgeGeos.set(r.edge.id, { totalLen: Math.max(exactLen, totalLen, 1) });
    });

    if (Number.isFinite(minX)) {
      const pad = 200;
      const vx = minX - pad, vy = minY - pad;
      const vw = Math.max(10, (maxX - minX) + pad * 2);
      const vh = Math.max(10, (maxY - minY) + pad * 2);
      edgesSvg.style.left = vx + 'px';
      edgesSvg.style.top = vy + 'px';
      edgesSvg.setAttribute('width', String(vw));
      edgesSvg.setAttribute('height', String(vh));
      edgesSvg.setAttribute('viewBox', `${vx} ${vy} ${vw} ${vh}`);
    }
  }

  // =========================================================================
  // 3. 镜头与播放状态机（与 engine/camera.rs & player.rs 完全同公式）
  // =========================================================================
  function viewportSize() {
    return { w: Math.max(1, window.innerWidth), h: Math.max(1, window.innerHeight) };
  }
  function unionRects(list) {
    if (!list.length) return null;
    let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
    for (const r of list) {
      if (r.x < x0) x0 = r.x;
      if (r.y < y0) y0 = r.y;
      if (r.x + r.w > x1) x1 = r.x + r.w;
      if (r.y + r.h > y1) y1 = r.y + r.h;
    }
    return { x: x0, y: y0, w: Math.max(1, x1 - x0), h: Math.max(1, y1 - y0) };
  }
  function freeVisualRect(f) {
    const r = freeRects.get(f.id);
    const topPad = (f.kind === 'frame' && f.text && f.text.trim().length > 0) ? 18.0 : 0.0;
    return { x: r.x, y: r.y - topPad, w: r.w, h: r.h + topPad };
  }
  function rectEdgeDist(a, b) {
    const dx = Math.max(a.x - (b.x + b.w), b.x - (a.x + a.w), 0);
    const dy = Math.max(a.y - (b.y + b.h), b.y - (a.y + a.h), 0);
    return Math.hypot(dx, dy);
  }
  function rectContains(r, px, py) {
    return px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h;
  }
  let showProgress = Boolean(DATA.show_progress && DATA.chapters && DATA.chapters.length > 0);
  function topProgressInset() {
    return (showProgress && DATA.chapters && DATA.chapters.length > 0) ? 42 : 0;
  }
  function focusBoundsCamera(vp, b, multiNode) {
    const top = topProgressInset();
    const safeTop = top > 0 ? top + 20 : 32;
    const safeBottom = 32;
    const availH = Math.max(1, vp.h - safeTop - safeBottom);
    const availW = multiNode ? vp.w * 0.86 : vp.w * 0.60;
    const s = Math.max(MIN_ZOOM, Math.min(1.6, Math.min(availW / b.w, availH / b.h)));
    const cx = b.x + b.w * 0.5, cy = b.y + b.h * 0.5;
    const targetCy = safeTop + availH * 0.5;
    return { s, tx: vp.w * 0.5 - cx * s, ty: targetCy - cy * s };
  }
  function overviewBoundsCamera(vp, b) {
    const top = topProgressInset();
    const s = Math.max(MIN_ZOOM, Math.min(1.2, Math.min(vp.w * 0.86 / b.w, Math.max(1, vp.h - 140 - top) * 0.9 / b.h)));
    const cx = b.x + b.w * 0.5, cy = b.y + b.h * 0.5;
    return { s, tx: vp.w * 0.5 - cx * s, ty: (vp.h * 0.5 + top * 0.5 - 10) - cy * s };
  }
  function interpolateCamera(a, b, vp, t) {
    const s0 = Math.max(a.s, MIN_ZOOM), s1 = Math.max(b.s, MIN_ZOOM);
    if (Math.abs(s1 - s0) < 1e-4) {
      return { s: a.s + (b.s - a.s) * t, tx: a.tx + (b.tx - a.tx) * t, ty: a.ty + (b.ty - a.ty) * t };
    }
    const hw = vp.w * 0.5, hh = vp.h * 0.5;
    const cx0 = (hw - a.tx) / s0, cy0 = (hh - a.ty) / s0;
    const cx1 = (hw - b.tx) / s1, cy1 = (hh - b.ty) / s1;
    const s = s0 * Math.pow(s1 / s0, t);
    const cx = cx0 + (cx1 - cx0) * t;
    const cy = cy0 + (cy1 - cy0) * t;
    return { s, tx: hw - cx * s, ty: hh - cy * s };
  }
  function recommendedPlayDuration(a, b, vp, baseSecs) {
    const s0 = Math.max(a.s, MIN_ZOOM), s1 = Math.max(b.s, MIN_ZOOM);
    const zoomDelta = Math.abs(Math.log(s1 / s0));
    const hw = vp.w * 0.5, hh = vp.h * 0.5;
    const dx = (hw - b.tx) / s1 - (hw - a.tx) / s0;
    const dy = (hh - b.ty) / s1 - (hh - a.ty) / s0;
    const avgS = Math.sqrt(s0 * s1);
    const panScreens = (Math.hypot(dx, dy) * avgS) / vp.w;
    const effort = clamp(zoomDelta * 0.75 + panScreens * 0.55, 0, 1.25);
    return baseSecs * (0.92 + 0.24 * effort);
  }

  const player = {
    step: 0,
    overview: false,
    peek: null,
    previewAll: false,
    endingOverview: false
  };

  function isNodeRevealed(nid) {
    const r = rankMap.get(nid);
    return r !== undefined && r <= player.step;
  }
  function isFreeRevealed(fid) {
    if (player.previewAll) return true;
    const nearest = freeNearestMap.get(fid);
    return nearest ? isNodeRevealed(nearest) : false;
  }
  function isInCurrentStep(nid) {
    const g = DATA.steps[player.step] || [];
    return g.includes(nid);
  }
  function isInFocusSet(nid) {
    if (player.peek) return player.peek === nid;
    return isInCurrentStep(nid);
  }
  function nodeVisual(nid) {
    const r = rankMap.get(nid);
    if (r === undefined) return 'hidden';
    if (r > player.step) return player.previewAll ? 'ghost' : 'hidden';
    if (player.overview) return 'revealed';
    if (player.peek === nid) return 'peeking';
    if (isInCurrentStep(nid)) return player.peek ? 'current_dimmed' : 'current';
    return 'revealed';
  }
  function edgeVisual(e) {
    const ok = isNodeRevealed(e.from) && isNodeRevealed(e.to);
    if (!ok) return player.previewAll ? 'pending_ghost' : 'hidden';
    if (!player.overview && isInFocusSet(e.to)) return 'highlighted';
    return 'revealed';
  }
  function targetHighlightStrength(vis) {
    if (vis === 'current') return 1.0;
    if (vis === 'current_dimmed') return 0.35;
    return 0.0;
  }
  function targetCamera() {
    const vp = viewportSize();
    if (player.overview) {
      const rects = [];
      for (const n of DATA.nodes) {
        if (player.previewAll || isNodeRevealed(n.id)) rects.push(nodeRects.get(n.id));
      }
      for (const f of DATA.frees) {
        if (isFreeRevealed(f.id)) rects.push(freeVisualRect(f));
      }
      const u = unionRects(rects);
      return u ? overviewBoundsCamera(vp, u) : { s: 1, tx: vp.w * 0.5, ty: vp.h * 0.5 };
    } else {
      const focus = player.peek ? [player.peek] : (DATA.steps[player.step] || []);
      const focusSet = new Set(focus);
      const focusGroups = new Set();
      for (const nid of focus) {
        const n = nodeMap.get(nid);
        if (n && n.group_id) focusGroups.add(n.group_id);
      }
      const rects = focus.map((id) => nodeRects.get(id)).filter(Boolean);
      for (const f of DATA.frees) {
        const lockedWithFocus = f.group_id && focusGroups.has(f.group_id);
        let companion = false;
        if (f.kind === 'frame') {
          const fr = freeRects.get(f.id);
          let hasFocus = false, hasOther = false;
          for (const n of DATA.nodes) {
            const nr = nodeRects.get(n.id);
            if (rectContains(fr, nr.x + nr.w * 0.5, nr.y + nr.h * 0.5)) {
              if (focusSet.has(n.id)) hasFocus = true;
              else if (isNodeRevealed(n.id)) hasOther = true;
            }
          }
          companion = hasFocus && !hasOther;
        } else if (f.kind === 'label') {
          const nearest = freeNearestMap.get(f.id);
          if (nearest && focusSet.has(nearest)) {
            const nr = nodeRects.get(nearest);
            if (nr && rectEdgeDist(freeRects.get(f.id), nr) <= 140) companion = true;
          }
        }
        if (lockedWithFocus || companion) rects.push(freeVisualRect(f));
      }
      const u = unionRects(rects);
      return u ? focusBoundsCamera(vp, u, focus.length > 1) : { s: 1, tx: vp.w * 0.5, ty: vp.h * 0.5 };
    }
  }

  // =========================================================================
  // 4. 动画轨道（与 ui/play_anim.rs 完全同时间线）
  // =========================================================================
  function settledTrack(vis) {
    return { targetVisible: vis, startedAt: -100, stagger: 0, fromValue: vis ? 1 : 0 };
  }
  function evalTrack(tr, now, delay, dur, easeFn) {
    const effDelay = tr.targetVisible ? delay + tr.stagger : 0;
    const elapsed = now - tr.startedAt - effDelay;
    if (elapsed <= 0) return tr.fromValue;
    if (dur <= 0 || elapsed >= dur) return tr.targetVisible ? 1 : 0;
    const eased = easeFn(clamp(elapsed / dur, 0, 1));
    const to = tr.targetVisible ? 1 : 0;
    return tr.fromValue + (to - tr.fromValue) * eased;
  }
  function trackActive(tr, now, maxDelay, maxDur) {
    const effDelay = tr.targetVisible ? maxDelay + tr.stagger : 0;
    return (now - tr.startedAt) < (effDelay + maxDur);
  }
  function evalScalar(sc, now, dur, easeFn) {
    const elapsed = now - sc.startedAt;
    if (elapsed <= 0) return sc.from;
    if (dur <= 0 || elapsed >= dur) return sc.to;
    return sc.from + (sc.to - sc.from) * easeFn(clamp(elapsed / dur, 0, 1));
  }

  const anim = {
    nodes: new Map(),
    highlights: new Map(),
    edges: new Map(),
    frees: new Map(),
    ghostPreview: settledTrack(false),
    hud: { targetVisible: true, startedAt: 0, stagger: 0, fromValue: 0 }
  };

  const camAnim = {
    from: { s: 1, tx: 0, ty: 0 },
    to: { s: 1, tx: 0, ty: 0 },
    vp: viewportSize(),
    startSecs: 0,
    durationSecs: 0,
    active: false
  };

  function sampleCam(now) {
    if (!camAnim.active || camAnim.durationSecs <= 0) return camAnim.to;
    const raw = clamp((now - camAnim.startSecs) / camAnim.durationSecs, 0, 1);
    if (raw >= 1) {
      camAnim.active = false;
      return camAnim.to;
    }
    return interpolateCamera(camAnim.from, camAnim.to, camAnim.vp, EASE_CAMERA(raw));
  }
  function animateCamTo(target, now) {
    const vp = viewportSize();
    const cur = sampleCam(now);
    const dur = recommendedPlayDuration(cur, target, vp, MOTION.cameraPlay);
    camAnim.from = cur;
    camAnim.to = target;
    camAnim.vp = vp;
    camAnim.startSecs = now;
    camAnim.durationSecs = dur;
    camAnim.active = true;
  }
  function snapCamTo(target) {
    camAnim.from = target;
    camAnim.to = target;
    camAnim.vp = viewportSize();
    camAnim.active = false;
  }

  function initAnim(now) {
    for (const n of DATA.nodes) {
      anim.nodes.set(n.id, settledTrack(isNodeRevealed(n.id)));
      const hl = targetHighlightStrength(nodeVisual(n.id));
      anim.highlights.set(n.id, { from: 0, to: hl, startedAt: now });
    }
    for (const e of DATA.edges) {
      const vis = isNodeRevealed(e.from) && isNodeRevealed(e.to);
      anim.edges.set(e.id, settledTrack(vis));
    }
    for (const f of DATA.frees) {
      anim.frees.set(f.id, settledTrack(isFreeRevealed(f.id)));
    }
    anim.ghostPreview = settledTrack(false);
    anim.hud = settledTrack(isEmbeddedPassive());
  }

  function snapAnimToState() {
    anim.ghostPreview = settledTrack(player.previewAll);
    for (const n of DATA.nodes) {
      anim.nodes.set(n.id, settledTrack(isNodeRevealed(n.id)));
      const hl = targetHighlightStrength(nodeVisual(n.id));
      anim.highlights.set(n.id, { from: hl, to: hl, startedAt: -100 });
    }
    for (const e of DATA.edges) {
      anim.edges.set(e.id, settledTrack(isNodeRevealed(e.from) && isNodeRevealed(e.to)));
    }
    for (const f of DATA.frees) {
      anim.frees.set(f.id, settledTrack(isFreeRevealed(f.id)));
    }
  }

  function ghostFactor(now) {
    if (anim.ghostPreview.targetVisible) {
      return evalTrack(anim.ghostPreview, now, MOTION.ghostFadeDelay, MOTION.ghostFade, EASE_STD);
    }
    return evalTrack(anim.ghostPreview, now, 0, MOTION.ghostHide, EASE_STD);
  }

  function syncAnim(now) {
    const curGroup = DATA.steps[player.step] || [];
    const staggerFor = (nid) => {
      const pos = curGroup.indexOf(nid);
      return pos >= 0 ? pos * MOTION.stepStagger : 0;
    };

    if (anim.ghostPreview.targetVisible !== player.previewAll) {
      anim.ghostPreview = {
        targetVisible: player.previewAll,
        startedAt: now,
        stagger: 0,
        fromValue: ghostFactor(now)
      };
    }

    for (const n of DATA.nodes) {
      const target = isNodeRevealed(n.id);
      const prev = anim.nodes.get(n.id) || settledTrack(false);
      if (prev.targetVisible !== target) {
        const curVal = evalTrack(prev, now, MOTION.nodeFadeDelay, MOTION.nodeFade, EASE_STD);
        anim.nodes.set(n.id, {
          targetVisible: target,
          startedAt: now,
          stagger: target ? staggerFor(n.id) : 0,
          fromValue: curVal
        });
      }
      const targetHl = targetHighlightStrength(nodeVisual(n.id));
      const prevHl = anim.highlights.get(n.id) || { from: 0, to: 0, startedAt: -100 };
      if (Math.abs(prevHl.to - targetHl) > 1e-3) {
        anim.highlights.set(n.id, {
          from: evalScalar(prevHl, now, MOTION.highlightFade, EASE_STD),
          to: targetHl,
          startedAt: now
        });
      }
    }

    for (const e of DATA.edges) {
      const target = isNodeRevealed(e.from) && isNodeRevealed(e.to);
      const prev = anim.edges.get(e.id) || settledTrack(false);
      if (prev.targetVisible !== target) {
        const curVal = evalTrack(prev, now, MOTION.edgeDrawDelay, MOTION.edgeDraw, EASE_EDGE);
        anim.edges.set(e.id, {
          targetVisible: target,
          startedAt: now,
          stagger: target ? staggerFor(e.to) : 0,
          fromValue: curVal
        });
      }
    }

    for (const f of DATA.frees) {
      const nearest = freeNearestMap.get(f.id);
      const target = nearest ? isNodeRevealed(nearest) : false;
      const prev = anim.frees.get(f.id) || settledTrack(false);
      if (prev.targetVisible !== target) {
        const curVal = evalTrack(prev, now, MOTION.freeFadeDelay, MOTION.freeFade, EASE_STD);
        anim.frees.set(f.id, {
          targetVisible: target,
          startedAt: now,
          stagger: target && nearest ? staggerFor(nearest) : 0,
          fromValue: curVal
        });
      }
    }
  }

  function setHudVisible(vis, now) {
    if (anim.hud.targetVisible !== vis) {
      const cur = evalTrack(anim.hud, now, 0, MOTION.hudFade, EASE_STD);
      anim.hud = { targetVisible: vis, startedAt: now, stagger: 0, fromValue: cur };
      scheduleFrame();
    }
  }

  function anyAnimating(now) {
    if (camAnim.active && (now - camAnim.startSecs) < camAnim.durationSecs) return true;
    if (trackActive(anim.hud, now, 0, MOTION.hudFade)) return true;
    const gDur = anim.ghostPreview.targetVisible ? MOTION.ghostFade : MOTION.ghostHide;
    if (trackActive(anim.ghostPreview, now, MOTION.ghostFadeDelay, gDur)) return true;
    for (const sc of anim.highlights.values()) {
      if ((now - sc.startedAt) < MOTION.highlightFade) return true;
    }
    for (const tr of anim.nodes.values()) {
      if (trackActive(tr, now, MOTION.nodeScaleDelay, Math.max(MOTION.nodeScale, MOTION.nodeFade))) return true;
    }
    for (const tr of anim.edges.values()) {
      if (trackActive(tr, now, MOTION.edgeArrowDelay, Math.max(MOTION.edgeArrowFade, MOTION.edgeDraw))) return true;
    }
    for (const tr of anim.frees.values()) {
      if (trackActive(tr, now, MOTION.freeFadeDelay, MOTION.freeFade)) return true;
    }
    return false;
  }

  // =========================================================================
  // 5. 帧渲染
  // =========================================================================
  function updateHudControls() {
    const canPrev = player.step > 0 || player.overview || player.peek !== null;
    hudPrevBtn.disabled = !canPrev;
    hudCurEl.textContent = String(player.step + 1).padStart(2, '0');
    hudOverviewBtn.classList.toggle('active', player.overview);
    for (let i = 0; i < hudDotEls.length; i++) {
      const dot = hudDotEls[i];
      if (i === player.step) {
        dot.style.width = '14px';
        dot.style.background = 'var(--ui-accent)';
      } else if (i < player.step) {
        dot.style.width = '5px';
        dot.style.background = isDark ? '#aeaeb2' : '#8e8e93';
      } else {
        dot.style.width = '5px';
        dot.style.background = isDark ? '#48484a' : '#d1d1d6';
      }
    }
  }

  let rafId = null;
  function scheduleFrame() {
    if (rafId === null) {
      rafId = requestAnimationFrame(renderFrame);
    }
  }
  themeRenderHook = () => {
    updateHudControls();
    scheduleFrame();
  };

  function renderFrame() {
    rafId = null;
    const now = nowSecs();
    const cam = sampleCam(now);
    const ghost = ghostFactor(now);

    // 1. 世界变换与世界锁定点阵网格
    worldEl.style.transform = `translate3d(${cam.tx.toFixed(3)}px, ${cam.ty.toFixed(3)}px, 0) scale(${cam.s.toFixed(6)})`;
    const gridSpacing = BASE_DOT_SPACING * cam.s;
    const gridOpacity = clamp((cam.s - DOT_FADE_MIN) / (DOT_FADE_MAX - DOT_FADE_MIN), 0, 1);
    if (gridOpacity > 0.01 && gridSpacing > 0.5) {
      dotGridEl.style.opacity = gridOpacity.toFixed(3);
      dotGridEl.style.backgroundSize = `${gridSpacing.toFixed(3)}px ${gridSpacing.toFixed(3)}px`;
      dotGridEl.style.backgroundPosition = `${(cam.tx - gridSpacing * 0.5).toFixed(3)}px ${(cam.ty - gridSpacing * 0.5).toFixed(3)}px`;
    } else {
      dotGridEl.style.opacity = '0';
    }

    // 2. 卡片
    for (const n of DATA.nodes) {
      const el = nodeEls.get(n.id);
      const vis = nodeVisual(n.id);
      const tr = anim.nodes.get(n.id);
      let opacity, offsetY;
      if (vis === 'ghost') {
        opacity = GHOST_NODE_OPACITY * ghost;
        offsetY = 0;
      } else {
        opacity = evalTrack(tr, now, MOTION.nodeFadeDelay, MOTION.nodeFade, EASE_STD);
        if (!tr.targetVisible && ghost > 0.005) {
          opacity = Math.max(opacity, GHOST_NODE_OPACITY * ghost);
          offsetY = 0;
        } else {
          const slide = evalTrack(tr, now, MOTION.nodeScaleDelay, MOTION.nodeScale, EASE_SPRING);
          offsetY = (1 - slide) * 14.0;
        }
      }

      if (opacity <= 0.003) {
        el.style.visibility = 'hidden';
        el.style.pointerEvents = 'none';
        continue;
      }
      el.style.visibility = 'visible';
      el.style.opacity = opacity.toFixed(4);
      const clickable = player.previewAll || isNodeRevealed(n.id);
      el.style.pointerEvents = clickable ? 'auto' : 'none';
      el.classList.toggle('clickable', clickable);

      const rotPart = Math.abs(n.rotation) > 0.01 ? ` rotate(${n.rotation}deg)` : '';
      el.style.transform = `translate3d(0, ${offsetY.toFixed(2)}px, 0)${rotPart}`;

      const hl = clamp(evalScalar(anim.highlights.get(n.id), now, MOTION.highlightFade, EASE_STD), 0, 1);
      const isPeeking = vis === 'peeking';
      const shadowAlpha = isPeeking ? 1.0 : clamp((hl - 0.35) / 0.65, 0, 1);

      const FOCUS_RING_LIGHT = {
        default: '125, 122, 114',
        soft: '156, 146, 130',
        dark: '74, 72, 67',
        accent: '184, 92, 63',
        sticky: '196, 154, 82',
        sage: '106, 148, 111',
        sky: '100, 139, 176',
        rose: '194, 118, 110',
        lavender: '138, 119, 176',
        code: '90, 87, 81'
      };
      const FOCUS_RING_DARK = {
        default: '142, 138, 128',
        soft: '158, 149, 133',
        dark: '184, 178, 166',
        accent: '212, 122, 93',
        sticky: '201, 165, 92',
        sage: '127, 168, 134',
        sky: '124, 166, 204',
        rose: '207, 134, 126',
        lavender: '166, 146, 204',
        code: '138, 134, 124'
      };
      const ringKey = n.kind === 'code' ? 'code' : (n.style || 'default');
      const ringMap = isDark ? FOCUS_RING_DARK : FOCUS_RING_LIGHT;
      const ringRgb = ringMap[ringKey] || ringMap.default;

      const shadows = [];
      if (hl > 0.01) {
        const gapRgb = isDark ? '23, 22, 20' : '250, 249, 245';
        shadows.push(`0 0 0 3px rgba(${gapRgb}, ${clamp(hl * 2.5, 0, 1).toFixed(3)})`);
        shadows.push(`0 0 0 5px rgba(${ringRgb}, ${hl.toFixed(3)})`);
      }
      if (shadowAlpha > 0.01) {
        const shRgb = isDark ? '0, 0, 0' : '20, 20, 19';
        const shBase = isDark ? 0.36 : 0.10;
        shadows.push(`0 12px 32px rgba(${shRgb}, ${(shBase * shadowAlpha).toFixed(4)})`);
      }
      el.style.boxShadow = shadows.length ? shadows.join(', ') : 'none';
      const peekEl = nodePeekEls.get(n.id);
      peekEl.style.borderColor = `rgb(${ringRgb})`;
      peekEl.style.opacity = isPeeking ? '1' : '0';
      nodeGhostEls.get(n.id).style.opacity = vis === 'ghost' ? '1' : '0';
    }

    // 3. 连线
    for (const e of DATA.edges) {
      const dom = edgeDom.get(e.id);
      const geo = edgeGeos.get(e.id);
      if (!dom || !geo) continue;
      const vis = edgeVisual(e);
      const tr = anim.edges.get(e.id);
      let draw, arrowOp, labelOp;
      if (vis === 'pending_ghost') {
        if (ghost > 0.005) {
          draw = 1; arrowOp = GHOST_EDGE_ARROW_OPACITY * ghost; labelOp = GHOST_EDGE_LABEL_OPACITY * ghost;
        } else {
          draw = 0; arrowOp = 0; labelOp = 0;
        }
      } else {
        draw = evalTrack(tr, now, MOTION.edgeDrawDelay, MOTION.edgeDraw, EASE_EDGE);
        arrowOp = evalTrack(tr, now, MOTION.edgeArrowDelay, MOTION.edgeArrowFade, EASE_STD);
        labelOp = evalTrack(tr, now, MOTION.edgeLabelDelay, MOTION.edgeLabelFade, EASE_STD);
        if (!tr.targetVisible && ghost > 0.005) {
          draw = 1;
          arrowOp = Math.max(arrowOp, GHOST_EDGE_ARROW_OPACITY * ghost);
          labelOp = Math.max(labelOp, GHOST_EDGE_LABEL_OPACITY * ghost);
        }
      }

      const isGhostEdge = (vis === 'pending_ghost' || vis === 'hidden') && ghost > 0.005;
      let strokeColor;
      if (vis === 'highlighted') strokeColor = isDark ? '#d98468' : '#cc785c';
      else if (isGhostEdge) {
        const pendRgb = isDark ? '73, 69, 62' : '212, 202, 187';
        strokeColor = `rgba(${pendRgb}, ${(0.55 * ghost).toFixed(4)})`;
      } else {
        strokeColor = isDark ? 'rgba(217, 132, 104, 0.50)' : 'rgba(204, 120, 92, 0.42)';
      }

      if (draw <= 0.003) {
        dom.path.style.visibility = 'hidden';
      } else {
        dom.path.style.visibility = 'visible';
        dom.path.setAttribute('stroke', strokeColor);
        dom.path.setAttribute('stroke-width', Math.max(2.5, 0.8 / Math.max(cam.s, 0.08)).toFixed(2));
        if (isGhostEdge) {
          const dashW = clamp(5.5 / Math.max(cam.s, 0.08), 8, 26);
          const gapW = clamp(5.0 / Math.max(cam.s, 0.08), 7, 22);
          dom.path.setAttribute('stroke-dasharray', `${dashW.toFixed(1)} ${gapW.toFixed(1)}`);
          dom.path.setAttribute('stroke-dashoffset', '0');
        } else if (draw >= 0.999) {
          dom.path.removeAttribute('stroke-dasharray');
          dom.path.removeAttribute('stroke-dashoffset');
        } else {
          dom.path.setAttribute('stroke-dasharray', String(geo.totalLen));
          dom.path.setAttribute('stroke-dashoffset', String(geo.totalLen * (1 - draw)));
        }
      }

      if (arrowOp <= 0.01) {
        dom.arrow.style.visibility = 'hidden';
      } else {
        dom.arrow.style.visibility = 'visible';
        dom.arrow.setAttribute('fill', strokeColor);
        dom.arrow.setAttribute('fill-opacity', arrowOp.toFixed(3));
      }

      if (dom.labelEl) {
        if (labelOp <= 0.01) {
          dom.labelEl.style.visibility = 'hidden';
        } else {
          dom.labelEl.style.visibility = 'visible';
          dom.labelEl.style.opacity = labelOp.toFixed(3);
        }
      }
    }

    // 4. 自由元素
    for (const f of DATA.frees) {
      const el = freeEls.get(f.id);
      const tr = anim.frees.get(f.id);
      let op = evalTrack(tr, now, MOTION.freeFadeDelay, MOTION.freeFade, EASE_STD);
      if (!tr.targetVisible && ghost > 0.005) op = Math.max(op, GHOST_NODE_OPACITY * ghost);
      if (op <= 0.005) {
        el.style.visibility = 'hidden';
      } else {
        el.style.visibility = 'visible';
        el.style.opacity = op.toFixed(3);
      }
    }

    // 5. HUD 与缩放百分比
    const hudOp = evalTrack(anim.hud, now, 0, MOTION.hudFade, EASE_STD);
    hudWrap.style.opacity = hudOp.toFixed(3);
    const hudInteractive = hudOp > 0.05 ? 'auto' : 'none';
    hudBar.style.pointerEvents = hudInteractive;
    hudZoomEl.style.pointerEvents = hudInteractive;
    hudZoomEl.textContent = Math.round(cam.s * 100) + '%';

    if (anyAnimating(now)) scheduleFrame();
  }

  // =========================================================================
  // 6. 交互逻辑（1:1 播放状态机 + 方案 A 自由缩放平移与一键归位）
  // =========================================================================
  let freeCamera = false;
  let lastViewport = viewportSize();
  const isEmbedded = (() => {
    try { return window.self !== window.top; }
    catch (_) { return true; }
  })();
  function isEmbeddedPassive() {
    return isEmbedded && !isFullscreen();
  }
  function setFreeCamera(next) {
    freeCamera = next;
    stageEl.style.touchAction = (isEmbeddedPassive() && !freeCamera) ? 'pan-y' : 'none';
  }
  setFreeCamera(false);

  function zoomCameraAround(cam, ax, ay, factor) {
    const newS = clamp(cam.s * factor, MIN_ZOOM, MAX_ZOOM);
    const wx = (ax - cam.tx) / cam.s;
    const wy = (ay - cam.ty) / cam.s;
    return { s: newS, tx: ax - wx * newS, ty: ay - wy * newS };
  }

  function panCameraBy(dx, dy) {
    const cam = sampleCam(nowSecs());
    snapCamTo({ s: cam.s, tx: cam.tx + dx, ty: cam.ty + dy });
    setFreeCamera(true);
    scheduleFrame();
  }

  function zoomCameraAt(ax, ay, factor) {
    const cam = sampleCam(nowSecs());
    snapCamTo(zoomCameraAround(cam, ax, ay, factor));
    setFreeCamera(true);
    scheduleFrame();
  }

  function resetFreeCamera() {
    setFreeCamera(false);
    animateCamTo(targetCamera(), nowSecs());
    scheduleFrame();
  }

  const cpRootEl = document.getElementById('chapter-progress');
  const cpSegEls = Array.from(document.querySelectorAll('#chapter-progress .cp-seg'));
  const cpLabelEl = document.getElementById('cp-label');
  const cpTitleEl = document.getElementById('cp-title');
  const hudProgressBtn = document.getElementById('hud-progress');

  function updateChapterProgress() {
    if (!DATA.chapters || DATA.chapters.length === 0 || cpSegEls.length === 0) return;
    if (cpRootEl) {
      cpRootEl.style.display = showProgress ? 'flex' : 'none';
    }
    if (hudProgressBtn) {
      hudProgressBtn.classList.toggle('active', showProgress);
    }
    let activeTitle = '';
    DATA.chapters.forEach((ch, idx) => {
      const segEl = cpSegEls[idx];
      if (!segEl) return;
      const fillEl = segEl.querySelector('.cp-fill');
      let fill = 0;
      let isActive = false;
      if (player.step >= ch.end_step) {
        fill = 100;
      } else if (player.step >= ch.start_step) {
        isActive = true;
        fill = clamp(((player.step - ch.start_step + 1) / Math.max(1, ch.step_count)) * 100, 0, 100);
        if (ch.title) activeTitle = ch.title;
      }
      segEl.classList.toggle('active', isActive);
      if (fillEl) fillEl.style.width = fill.toFixed(2) + '%';
    });
    if (cpLabelEl && cpTitleEl) {
      if (activeTitle) {
        cpTitleEl.textContent = activeTitle;
        cpLabelEl.style.display = 'flex';
      } else {
        cpLabelEl.style.display = 'none';
      }
    }
  }

  if (hudProgressBtn) {
    hudProgressBtn.addEventListener('click', (ev) => {
      ev.stopPropagation();
      showProgress = !showProgress;
      updateChapterProgress();
      if (!freeCamera) {
        animateCamTo(targetCamera(), nowSecs());
        scheduleFrame();
      }
    });
  }

  cpSegEls.forEach((segEl) => {
    segEl.addEventListener('click', (ev) => {
      ev.stopPropagation();
      const targetStep = Number(segEl.getAttribute('data-start'));
      if (!Number.isFinite(targetStep) || targetStep < 0 || targetStep >= DATA.steps.length) return;
      player.step = targetStep;
      player.overview = false;
      player.previewAll = false;
      player.endingOverview = false;
      player.peek = null;
      syncPlayback(true);
    });
  });

  function syncPlayback(instantElements) {
    setFreeCamera(false);
    const now = nowSecs();
    if (instantElements) snapAnimToState();
    else syncAnim(now);
    animateCamTo(targetCamera(), now);
    updateHudControls();
    updateChapterProgress();
    scheduleFrame();
  }

  function advanceProgress() {
    if (player.step + 1 < DATA.steps.length) {
      player.step += 1;
      player.overview = false;
      player.endingOverview = false;
      player.peek = null;
    } else {
      player.overview = true;
      player.endingOverview = true;
    }
  }

  function doNext() {
    if (player.peek !== null && !player.overview) {
      player.peek = null;
      if (player.step + 1 < DATA.steps.length) advanceProgress();
      syncPlayback(false);
      return;
    }
    if (player.overview) {
      player.overview = false;
      player.previewAll = false;
      player.endingOverview = false;
      syncPlayback(false);
      return;
    }
    advanceProgress();
    syncPlayback(false);
  }

  function doPrev() {
    if (player.overview) {
      player.overview = false;
      player.previewAll = false;
      player.endingOverview = false;
    } else if (player.peek !== null) {
      player.peek = null;
    } else if (player.step > 0) {
      player.step -= 1;
    } else if (freeCamera) {
      resetFreeCamera();
      return;
    } else {
      return;
    }
    syncPlayback(false);
  }

  function doHome() {
    player.step = 0;
    player.overview = false;
    player.peek = null;
    player.previewAll = false;
    player.endingOverview = false;
    syncPlayback(true);
  }

  function doEnd() {
    player.step = DATA.steps.length - 1;
    player.overview = false;
    player.peek = null;
    player.previewAll = false;
    player.endingOverview = false;
    syncPlayback(true);
  }

  function doToggleOverview() {
    if (player.overview || player.previewAll) {
      player.overview = false;
      player.previewAll = false;
      player.endingOverview = false;
    } else {
      player.overview = true;
      player.endingOverview = false;
    }
    syncPlayback(false);
  }

  function doEnterPreviewAll() {
    if (player.previewAll && player.overview) return;
    player.previewAll = true;
    player.overview = true;
    player.endingOverview = false;
    syncPlayback(false);
  }

  let suppressClickUntil = 0;

  function handleClickNode(nid) {
    if (performance.now() < suppressClickUntil) return;
    const rank = rankMap.get(nid);
    if (rank === undefined) return;
    if (player.previewAll) {
      player.step = rank;
      player.previewAll = false;
      player.overview = false;
      player.endingOverview = false;
      player.peek = null;
      syncPlayback(true);
      return;
    }
    if (rank > player.step) return;
    if (isInCurrentStep(nid)) {
      if (player.peek !== null || player.overview || freeCamera) {
        player.peek = null;
        player.overview = false;
        player.endingOverview = false;
        syncPlayback(false);
      }
    } else {
      if (player.overview || player.peek !== nid || freeCamera) {
        player.overview = false;
        player.endingOverview = false;
        player.peek = nid;
        syncPlayback(false);
      }
    }
  }

  // 鼠标空闲/键盘翻页隐藏光标 + 底部边缘 HUD 触发（兼容桌面与触屏）
  let hudInitialLocked = false;
  let hudHovered = false;
  let pointerNearBottom = false;
  let touchHudActive = false;
  let touchHudTimer = null;
  let lastMouseX = -1, lastMouseY = -1;

  function refreshHud() {
    setHudVisible(isEmbeddedPassive() || hudInitialLocked || hudHovered || pointerNearBottom || touchHudActive, nowSecs());
  }
  function showTouchHud(autoHideMs) {
    touchHudActive = true;
    refreshHud();
    if (touchHudTimer) clearTimeout(touchHudTimer);
    touchHudTimer = setTimeout(() => {
      touchHudActive = false;
      touchHudTimer = null;
      refreshHud();
    }, autoHideMs || 3200);
  }
  function hideTouchHud() {
    touchHudActive = false;
    if (touchHudTimer) { clearTimeout(touchHudTimer); touchHudTimer = null; }
    refreshHud();
  }
  function hideCursorOnFlip() {
    stageEl.classList.add('cursor-hidden');
  }

  // 桌面左键拖拽平移 + 双击空白归位 + 点击右下角缩放比归位
  let mouseDrag = null;
  stageEl.addEventListener('mousedown', (ev) => {
    if (ev.button !== 0) return;
    if (ev.target && ev.target.closest && (ev.target.closest('#hud-bar') || ev.target.closest('#hud-zoom') || ev.target.closest('#chapter-progress'))) return;
    mouseDrag = {
      startX: ev.clientX,
      startY: ev.clientY,
      lastX: ev.clientX,
      lastY: ev.clientY,
      dragging: false
    };
  });

  stageEl.addEventListener('click', () => {
    if (performance.now() < suppressClickUntil) return;
    if (player.peek !== null) {
      player.peek = null;
      syncPlayback(false);
    }
  });

  stageEl.addEventListener('dblclick', (ev) => {
    if (ev.target && ev.target.closest && (ev.target.closest('#hud-bar') || ev.target.closest('#hud-zoom') || ev.target.closest('.card-node.clickable'))) return;
    if (freeCamera) {
      resetFreeCamera();
    }
  });

  hudZoomEl.title = '点击恢复当前步视角 (0 / Esc)';
  hudZoomEl.addEventListener('click', (ev) => {
    ev.stopPropagation();
    resetFreeCamera();
  });

  window.addEventListener('mousemove', (ev) => {
    if (Math.abs(ev.clientX - lastMouseX) > 2 || Math.abs(ev.clientY - lastMouseY) > 2) {
      stageEl.classList.remove('cursor-hidden');
      lastMouseX = ev.clientX;
      lastMouseY = ev.clientY;
    }
    if (mouseDrag) {
      const totalDist = Math.hypot(ev.clientX - mouseDrag.startX, ev.clientY - mouseDrag.startY);
      if (!mouseDrag.dragging && totalDist >= 5) {
        mouseDrag.dragging = true;
        stageEl.classList.add('grabbing');
      }
      if (mouseDrag.dragging) {
        const dx = ev.clientX - mouseDrag.lastX;
        const dy = ev.clientY - mouseDrag.lastY;
        mouseDrag.lastX = ev.clientX;
        mouseDrag.lastY = ev.clientY;
        panCameraBy(dx, dy);
      }
    }
    const near = (window.innerHeight - ev.clientY) <= 54;
    if (near !== pointerNearBottom) {
      pointerNearBottom = near;
      refreshHud();
    }
  });

  window.addEventListener('mouseup', () => {
    if (!mouseDrag) return;
    if (mouseDrag.dragging) {
      suppressClickUntil = performance.now() + 260;
      stageEl.classList.remove('grabbing');
    }
    mouseDrag = null;
  });

  // 方案 A：外接鼠标滚轮直接缩放 · Mac 触控板双指捏合缩放 + 双指滑动平移
  let wheelStreamMode = null; // 'zoom' | 'pan'
  let wheelStreamLastAt = 0;

  stageEl.addEventListener('wheel', (ev) => {
    // iframe 嵌入态（非全屏）：普通滚轮 / 触控板双指滑直接放行给外层网页原生滚动，仅 ⌘/Ctrl + 滚轮或双指捏合缩放
    if (isEmbeddedPassive() && !ev.ctrlKey && !ev.metaKey) {
      return;
    }
    ev.preventDefault();
    stageEl.classList.remove('cursor-hidden');
    const nowMs = performance.now();

    // 1. 触控板双指捏合（ctrlKey）或按住 ⌘/Ctrl + 滚轮：始终以指针为中心缩放
    if (ev.ctrlKey || ev.metaKey) {
      wheelStreamMode = 'zoom';
      wheelStreamLastAt = nowMs;
      const dy = ev.deltaMode === 1 ? ev.deltaY * 24 : (ev.deltaMode === 2 ? ev.deltaY * 240 : ev.deltaY);
      const factor = Math.exp(clamp(-dy * 0.01, -0.35, 0.35));
      zoomCameraAt(ev.clientX, ev.clientY, factor);
      return;
    }

    // 2. 区分外接鼠标滚轮与触控板双指滑动（带 180ms 惯性流锁定，避免触控板尾帧跳变）
    if (nowMs - wheelStreamLastAt > 180 || !wheelStreamMode) {
      if (ev.deltaMode !== 0) {
        wheelStreamMode = 'zoom';
      } else if (Math.abs(ev.deltaX) > 0 || !Number.isInteger(ev.deltaY) || (Math.abs(ev.deltaY) > 0 && Math.abs(ev.deltaY) < 48)) {
        wheelStreamMode = 'pan';
      } else {
        wheelStreamMode = 'zoom';
      }
    }
    wheelStreamLastAt = nowMs;

    if (wheelStreamMode === 'pan') {
      panCameraBy(-ev.deltaX, -ev.deltaY);
    } else {
      const dy = ev.deltaMode === 1 ? ev.deltaY * 24 : (ev.deltaMode === 2 ? ev.deltaY * 240 : ev.deltaY);
      const factor = Math.exp(clamp(-dy * 0.0025, -0.35, 0.35));
      zoomCameraAt(ev.clientX, ev.clientY, factor);
    }
  }, { passive: false });

  // 阻止旧版 Safari 触控板双指手势触发整页浏览器缩放
  stageEl.addEventListener('gesturestart', (ev) => ev.preventDefault(), { passive: false });
  stageEl.addEventListener('gesturechange', (ev) => ev.preventDefault(), { passive: false });

  hudBar.addEventListener('mouseenter', () => { hudHovered = true; refreshHud(); });
  hudBar.addEventListener('mouseleave', () => { hudHovered = false; refreshHud(); });
  hudBar.addEventListener('click', (ev) => ev.stopPropagation());
  hudPrevBtn.addEventListener('click', (ev) => { ev.currentTarget.blur(); doPrev(); });
  hudNextBtn.addEventListener('click', (ev) => { ev.currentTarget.blur(); doNext(); });

  // HUD 全景按钮：短按切换已揭示全景，触屏长按 >= 450ms 进入全部幽灵全景（对应桌面长按 F）
  let ovHoldTimer = null;
  let ovHoldFired = false;
  hudOverviewBtn.addEventListener('touchstart', () => {
    ovHoldFired = false;
    if (ovHoldTimer) clearTimeout(ovHoldTimer);
    ovHoldTimer = setTimeout(() => {
      ovHoldFired = true;
      suppressClickUntil = performance.now() + 400;
      doEnterPreviewAll();
    }, MOTION.fHoldThreshold * 1000);
  }, { passive: true });
  hudOverviewBtn.addEventListener('touchend', () => {
    if (ovHoldTimer) { clearTimeout(ovHoldTimer); ovHoldTimer = null; }
  }, { passive: true });
  hudOverviewBtn.addEventListener('touchcancel', () => {
    if (ovHoldTimer) { clearTimeout(ovHoldTimer); ovHoldTimer = null; }
  }, { passive: true });
  hudOverviewBtn.addEventListener('click', (ev) => {
    ev.currentTarget.blur();
    if (ovHoldFired) { ovHoldFired = false; return; }
    doToggleOverview();
  });

  // 全屏切换（iPhone Safari 等不支持 Fullscreen API 的环境自动隐藏该按钮）
  const supportsFullscreen = Boolean(
    document.documentElement.requestFullscreen || document.documentElement.webkitRequestFullscreen
  );
  if (!supportsFullscreen) {
    hudFsBtn.style.display = 'none';
  }
  function isFullscreen() {
    return Boolean(document.fullscreenElement || document.webkitFullscreenElement);
  }
  function updateFullscreenIcon() {
    const fs = isFullscreen();
    fsEnterIco.style.display = fs ? 'none' : 'block';
    fsExitIco.style.display = fs ? 'block' : 'none';
    hudFsBtn.classList.toggle('active', fs);
  }
  function toggleFullscreen() {
    if (isFullscreen()) {
      const fn = document.exitFullscreen || document.webkitExitFullscreen;
      if (fn) fn.call(document);
    } else {
      const el = document.documentElement;
      const fn = el.requestFullscreen || el.webkitRequestFullscreen;
      if (fn) fn.call(el);
    }
  }
  hudFsBtn.addEventListener('click', (ev) => { ev.currentTarget.blur(); toggleFullscreen(); });
  document.addEventListener('fullscreenchange', () => {
    updateFullscreenIcon();
    setFreeCamera(false);
    refreshHud();
    lastViewport = viewportSize();
    snapCamTo(targetCamera());
    scheduleFrame();
  });
  document.addEventListener('webkitfullscreenchange', () => {
    updateFullscreenIcon();
    setFreeCamera(false);
    refreshHud();
    lastViewport = viewportSize();
    snapCamTo(targetCamera());
    scheduleFrame();
  });

  // 手机 / 平板触屏手势：双指无级捏合缩放+平移、放大时单指自由拖动、常规态左右滑翻页、双击空白归位
  let touchState = null;
  let lastEmptyTapAt = 0;
  function touchDist(t0, t1) {
    return Math.hypot(t1.clientX - t0.clientX, t1.clientY - t0.clientY);
  }
  function touchMid(t0, t1) {
    return { x: (t0.clientX + t1.clientX) * 0.5, y: (t0.clientY + t1.clientY) * 0.5 };
  }
  stageEl.addEventListener('touchstart', (ev) => {
    if (ev.target && ev.target.closest && (ev.target.closest('#hud-bar') || ev.target.closest('#hud-zoom') || ev.target.closest('#chapter-progress'))) return;
    if (ev.touches.length === 1) {
      const t = ev.touches[0];
      touchState = {
        mode: freeCamera ? 'free-pan' : 'swipe',
        startX: t.clientX,
        startY: t.clientY,
        lastX: t.clientX,
        lastY: t.clientY,
        moved: false,
        startTime: performance.now(),
        targetCard: Boolean(ev.target && ev.target.closest && ev.target.closest('.card-node.clickable'))
      };
    } else if (ev.touches.length === 2) {
      const mid = touchMid(ev.touches[0], ev.touches[1]);
      touchState = {
        mode: 'pinch',
        lastDist: Math.max(10, touchDist(ev.touches[0], ev.touches[1])),
        lastX: mid.x,
        lastY: mid.y
      };
    }
  }, { passive: true });

  stageEl.addEventListener('touchmove', (ev) => {
    if (!touchState) return;
    if (ev.touches.length === 2) {
      const dist = Math.max(10, touchDist(ev.touches[0], ev.touches[1]));
      const mid = touchMid(ev.touches[0], ev.touches[1]);
      if (touchState.mode !== 'pinch') {
        touchState = { mode: 'pinch', lastDist: dist, lastX: mid.x, lastY: mid.y };
        return;
      }
      const dx = mid.x - touchState.lastX;
      const dy = mid.y - touchState.lastY;
      const ratio = dist / Math.max(10, touchState.lastDist);
      touchState.lastDist = dist;
      touchState.lastX = mid.x;
      touchState.lastY = mid.y;
      const cam = sampleCam(nowSecs());
      const panned = { s: cam.s, tx: cam.tx + dx, ty: cam.ty + dy };
      snapCamTo(zoomCameraAround(panned, mid.x, mid.y, ratio));
      setFreeCamera(true);
      suppressClickUntil = performance.now() + 350;
      scheduleFrame();
      return;
    }
    if (ev.touches.length === 1) {
      const t = ev.touches[0];
      if (touchState.mode === 'free-pan') {
        const dx = t.clientX - touchState.lastX;
        const dy = t.clientY - touchState.lastY;
        touchState.lastX = t.clientX;
        touchState.lastY = t.clientY;
        if (!touchState.moved && Math.hypot(t.clientX - touchState.startX, t.clientY - touchState.startY) >= 6) {
          touchState.moved = true;
        }
        if (touchState.moved) {
          panCameraBy(dx, dy);
        }
      } else if (touchState.mode === 'swipe') {
        touchState.lastX = t.clientX;
        touchState.lastY = t.clientY;
      }
    }
  }, { passive: true });

  stageEl.addEventListener('touchcancel', () => {
    touchState = null;
  }, { passive: true });

  stageEl.addEventListener('touchend', (ev) => {
    if (!touchState) return;
    const st = touchState;
    if (ev.touches.length === 1 && st.mode === 'pinch') {
      // 从双指松开剩单指时平滑衔接单指拖动
      const t = ev.touches[0];
      touchState = {
        mode: 'free-pan',
        startX: t.clientX,
        startY: t.clientY,
        lastX: t.clientX,
        lastY: t.clientY,
        moved: true,
        startTime: performance.now(),
        targetCard: false
      };
      return;
    }
    if (ev.touches.length > 0) return;
    touchState = null;

    if (st.mode === 'pinch') {
      suppressClickUntil = performance.now() + 350;
      return;
    }

    const dx = st.lastX - st.startX;
    const dy = st.lastY - st.startY;
    const absX = Math.abs(dx);
    const absY = Math.abs(dy);
    const dt = performance.now() - st.startTime;

    if (st.mode === 'free-pan') {
      if (st.moved) {
        suppressClickUntil = performance.now() + 300;
        return;
      }
      if (!st.targetCard && dt < 350) {
        const nowMs = performance.now();
        if (nowMs - lastEmptyTapAt < 320) {
          lastEmptyTapAt = 0;
          suppressClickUntil = nowMs + 350;
          resetFreeCamera();
          return;
        }
        lastEmptyTapAt = nowMs;
        if (touchHudActive || hudInitialLocked) {
          hudInitialLocked = false;
          hideTouchHud();
        } else {
          showTouchHud(3200);
        }
      }
      return;
    }

    if (absX >= 45 && absX > absY * 1.2 && dt < 900) {
      suppressClickUntil = performance.now() + 350;
      if (dx < 0) doNext();
      else doPrev();
    } else if (!isEmbeddedPassive() && absY >= 55 && absY > absX * 1.3 && dt < 900) {
      suppressClickUntil = performance.now() + 350;
      if (dy < 0) {
        if (!player.overview) doToggleOverview();
      } else if (player.overview) {
        doToggleOverview();
      } else {
        showTouchHud(3200);
      }
    } else if (absX < 12 && absY < 12 && dt < 350 && !st.targetCard) {
      if (player.peek !== null) {
        suppressClickUntil = performance.now() + 350;
        player.peek = null;
        syncPlayback(false);
      } else if (touchHudActive || hudInitialLocked) {
        hudInitialLocked = false;
        hideTouchHud();
      } else {
        showTouchHud(3200);
      }
    }
  }, { passive: true });

  stageEl.addEventListener('touchcancel', () => {
    touchState = null;
  }, { passive: true });

  // 键盘与翻页笔控制（含短按/长按 F）
  let fDown = false;
  let fHoldTriggered = false;
  let fHoldTimer = null;

  window.addEventListener('keydown', (ev) => {
    if (ev.metaKey || ev.ctrlKey || ev.altKey) return;
    const key = ev.key;
    if (key === 'ArrowRight' || key === 'ArrowDown' || key === ' ' || key === 'Enter' || key === 'PageDown') {
      ev.preventDefault();
      hideCursorOnFlip();
      doNext();
    } else if (key === 'ArrowLeft' || key === 'ArrowUp' || key === 'Backspace' || key === 'PageUp') {
      ev.preventDefault();
      hideCursorOnFlip();
      doPrev();
    } else if (key === 'Home') {
      ev.preventDefault();
      hideCursorOnFlip();
      doHome();
    } else if (key === 'End') {
      ev.preventDefault();
      hideCursorOnFlip();
      doEnd();
    } else if (key === 'o' || key === 'O') {
      ev.preventDefault();
      hideCursorOnFlip();
      doToggleOverview();
    } else if (key === 'f' || key === 'F') {
      ev.preventDefault();
      if (ev.repeat || fDown) return;
      fDown = true;
      fHoldTriggered = false;
      fHoldTimer = setTimeout(() => {
        if (fDown) {
          fHoldTriggered = true;
          hideCursorOnFlip();
          doEnterPreviewAll();
        }
      }, MOTION.fHoldThreshold * 1000);
    } else if (key === '+' || key === '=') {
      ev.preventDefault();
      const vp = viewportSize();
      zoomCameraAt(vp.w * 0.5, vp.h * 0.5, 1.25);
    } else if (key === '-' || key === '_') {
      ev.preventDefault();
      const vp = viewportSize();
      zoomCameraAt(vp.w * 0.5, vp.h * 0.5, 0.8);
    } else if (key === '0') {
      ev.preventDefault();
      resetFreeCamera();
    } else if (key === 'Escape') {
      if (freeCamera) {
        ev.preventDefault();
        resetFreeCamera();
      } else if (player.overview || player.previewAll) {
        if (!player.endingOverview || player.previewAll) {
          ev.preventDefault();
          player.overview = false;
          player.previewAll = false;
          player.endingOverview = false;
          syncPlayback(false);
        }
      } else if (player.peek !== null) {
        ev.preventDefault();
        player.peek = null;
        syncPlayback(false);
      }
    }
  });

  window.addEventListener('keyup', (ev) => {
    if (ev.key === 'f' || ev.key === 'F') {
      if (!fDown) return;
      fDown = false;
      if (fHoldTimer) { clearTimeout(fHoldTimer); fHoldTimer = null; }
      if (fHoldTriggered) {
        fHoldTriggered = false;
      } else {
        hideCursorOnFlip();
        doToggleOverview();
      }
    }
  });

  window.addEventListener('blur', () => {
    fDown = false;
    fHoldTriggered = false;
    if (fHoldTimer) { clearTimeout(fHoldTimer); fHoldTimer = null; }
    if (mouseDrag && mouseDrag.dragging) stageEl.classList.remove('grabbing');
    mouseDrag = null;
  });

  window.addEventListener('resize', () => {
    recomputeGeometry();
    const newVp = viewportSize();
    if (freeCamera) {
      const cur = sampleCam(nowSecs());
      const wcX = (lastViewport.w * 0.5 - cur.tx) / cur.s;
      const wcY = (lastViewport.h * 0.5 - cur.ty) / cur.s;
      const ratio = Math.min(newVp.w / Math.max(1, lastViewport.w), newVp.h / Math.max(1, lastViewport.h));
      const newS = clamp(cur.s * ratio, MIN_ZOOM, MAX_ZOOM);
      snapCamTo({ s: newS, tx: newVp.w * 0.5 - wcX * newS, ty: newVp.h * 0.5 - wcY * newS });
    } else {
      const target = targetCamera();
      if (camAnim.active) {
        camAnim.to = target;
        camAnim.vp = newVp;
      } else {
        snapCamTo(target);
      }
    }
    lastViewport = newVp;
    scheduleFrame();
  });

  // =========================================================================
  // 7. 启动初始化
  // =========================================================================
  recomputeGeometry();
  const startNow = nowSecs();
  initAnim(startNow);
  snapCamTo(targetCamera());
  updateHudControls();
  updateChapterProgress();
  updateFullscreenIcon();
  scheduleFrame();

  setTimeout(() => {
    hudInitialLocked = false;
    refreshHud();
  }, MOTION.hudInitialShow * 1000);

  // 字体与图片就绪后再校准一次高度与连线端口，防跨平台字体细微偏差
  function recalibrateLayout() {
    recomputeGeometry();
    if (!camAnim.active) snapCamTo(targetCamera());
    scheduleFrame();
  }
  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(recalibrateLayout);
  }
  document.querySelectorAll('.img-slot img').forEach((img) => {
    if (!img.complete) img.addEventListener('load', recalibrateLayout, { once: true });
  });
})();
"##;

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

        let guide_html = export_board_to_html(&guide_board(), &assets, &opts);
        assert!(guide_html.contains("Telluma"));
        assert!(guide_html.contains("window.__TELLUMA_DATA__"));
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
        assert!(html.contains(r#"href=\"https://telluma.app\""#));
        assert!(html.contains(r#"href=\"https://example.com\""#));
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
        assert!(html.contains("<html lang=\"en\">"));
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
        assert!(auto_html.contains("<html lang=\"en\">"));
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
        assert!(dark_html.contains("<html lang=\"en\" data-theme=\"dark\">"));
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
        assert!(light_html.contains("<html lang=\"en\" data-theme=\"light\">"));
        assert!(light_html.contains("\"default_theme\":\"light\""));
    }

    #[test]
    fn releases_plain_wheel_and_vertical_touch_scroll_when_embedded_in_iframe() {
        let html = export_board_to_html(
            &sample_board(),
            &AssetStore::new(),
            &HtmlExportOptions::default(),
        );
        assert!(html.contains("window.self !== window.top"));
        assert!(html.contains("if (isEmbeddedPassive() && !ev.ctrlKey && !ev.metaKey)"));
        assert!(html.contains("stageEl.style.touchAction = (isEmbeddedPassive() && !freeCamera) ? 'pan-y' : 'none'"));
        assert!(html.contains("stageEl.addEventListener('touchcancel'"));
        assert!(html.contains("} else if (!isEmbeddedPassive() && absY >= 55"));
        assert!(html.contains("setHudVisible(isEmbeddedPassive() || hudInitialLocked"));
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
                markdown: "# H1\n## H2\n### 三级标题\n- 一级项\n  - 二级项\n1. 有序一\n  1. 有序二"
                    .into(),
                size: TextSize::M,
            },
        };
        let id = node.id;
        board.nodes.push(node);
        board.steps.push(vec![id]);
        let html = export_board_to_html(&board, &AssetStore::new(), &HtmlExportOptions::default());
        assert!(html.contains(r#"<div class=\"md-h3\">三级标题<\/div>"#));
        assert!(html.contains(r#"<div class=\"md-li md-li-sub md-list-cont\"><span class=\"md-bullet\">◦<\/span><span class=\"md-li-body\">二级项<\/span><\/div>"#));
        assert!(html.contains(r#"<div class=\"md-li md-li-sub md-list-cont\"><span class=\"md-num\">1<\/span><span class=\"md-li-body\">有序二<\/span><\/div>"#));
        assert!(html.contains(".md-li-sub {"));
        assert!(html.contains("--h3-size: 20.48px;"));
    }
}
