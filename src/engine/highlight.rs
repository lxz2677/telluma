//! Tree-sitter syntax highlighting and inline text-card markup parsing (no GPUI dependency).
//!
//! Both APIs output byte ranges ready to map directly onto GPUI `StyledText::with_highlights`.

use std::ops::Range;
use std::sync::OnceLock;

use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

use crate::model::{CodeLang, MarkdownLineKind, classify_markdown_line};

// =============================================================================
// Syntax highlighting (Tree-sitter)
// =============================================================================

/// Semantic token categories mapped to template `CodeColors` slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodeTokenKind {
    Keyword,
    String,
    Function,
    Comment,
    /// Object keys, struct fields, and member properties.
    Property,
    /// Numeric literals.
    Number,
    /// Brackets, delimiters, and operators softened so code structure pops.
    Punctuation,
    /// Leading `$` prompt in shell blocks.
    ShellPrompt,
    /// Leading status glyph (`●`, `✓`) in shell blocks.
    ShellStatus,
}

/// A highlighted byte span within a code string or single code line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeSpan {
    pub range: Range<usize>,
    pub kind: CodeTokenKind,
}

/// Recognized Tree-sitter capture names, ordered to match `highlight_index_to_kind`.
const CAPTURE_NAMES: &[&str] = &[
    "keyword",
    "constant.builtin",
    "string",
    "string.special",
    "escape",
    "function",
    "comment",
    "property",
    "number",
    "operator",
    "punctuation",
];

fn highlight_index_to_kind(index: usize) -> Option<CodeTokenKind> {
    match index {
        0 | 1 => Some(CodeTokenKind::Keyword),
        2 | 3 | 4 => Some(CodeTokenKind::String),
        5 => Some(CodeTokenKind::Function),
        6 => Some(CodeTokenKind::Comment),
        7 => Some(CodeTokenKind::Property),
        8 => Some(CodeTokenKind::Number),
        9 | 10 => Some(CodeTokenKind::Punctuation),
        _ => None,
    }
}

fn configure(mut config: HighlightConfiguration) -> HighlightConfiguration {
    config.configure(CAPTURE_NAMES);
    config
}

fn config_for(lang: CodeLang) -> &'static HighlightConfiguration {
    static PYTHON: OnceLock<HighlightConfiguration> = OnceLock::new();
    static TYPESCRIPT: OnceLock<HighlightConfiguration> = OnceLock::new();
    static JAVASCRIPT: OnceLock<HighlightConfiguration> = OnceLock::new();
    static RUST: OnceLock<HighlightConfiguration> = OnceLock::new();
    static SHELL: OnceLock<HighlightConfiguration> = OnceLock::new();
    static JSON: OnceLock<HighlightConfiguration> = OnceLock::new();

    match lang {
        CodeLang::Python => PYTHON.get_or_init(|| {
            // In `tree-sitter-python` 0.25, `@property` on `(attribute)` appears after
            // `@function.method` on `(call)`. Re-declaring the call rule last restores
            // method-call highlighting while keeping plain attribute access unhighlighted.
            let query = format!(
                "{}\n(call function: (attribute attribute: (identifier) @function.method))",
                tree_sitter_python::HIGHLIGHTS_QUERY
            );
            configure(
                HighlightConfiguration::new(
                    tree_sitter_python::LANGUAGE.into(),
                    "python",
                    &query,
                    "",
                    "",
                )
                .expect("bundled python highlight query must be valid"),
            )
        }),
        CodeLang::TypeScript => TYPESCRIPT.get_or_init(|| {
            // `tree-sitter-typescript`'s query extends the JavaScript highlight query.
            let combined = format!(
                "{}\n{}",
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                tree_sitter_typescript::HIGHLIGHTS_QUERY
            );
            configure(
                HighlightConfiguration::new(
                    tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                    "typescript",
                    &combined,
                    "",
                    tree_sitter_typescript::LOCALS_QUERY,
                )
                .expect("bundled typescript highlight query must be valid"),
            )
        }),
        CodeLang::JavaScript => JAVASCRIPT.get_or_init(|| {
            configure(
                HighlightConfiguration::new(
                    tree_sitter_javascript::LANGUAGE.into(),
                    "javascript",
                    tree_sitter_javascript::HIGHLIGHT_QUERY,
                    tree_sitter_javascript::INJECTIONS_QUERY,
                    tree_sitter_javascript::LOCALS_QUERY,
                )
                .expect("bundled javascript highlight query must be valid"),
            )
        }),
        CodeLang::Rust => RUST.get_or_init(|| {
            configure(
                HighlightConfiguration::new(
                    tree_sitter_rust::LANGUAGE.into(),
                    "rust",
                    tree_sitter_rust::HIGHLIGHTS_QUERY,
                    tree_sitter_rust::INJECTIONS_QUERY,
                    "",
                )
                .expect("bundled rust highlight query must be valid"),
            )
        }),
        CodeLang::Shell => SHELL.get_or_init(|| {
            configure(
                HighlightConfiguration::new(
                    tree_sitter_bash::LANGUAGE.into(),
                    "bash",
                    tree_sitter_bash::HIGHLIGHT_QUERY,
                    "",
                    "",
                )
                .expect("bundled bash highlight query must be valid"),
            )
        }),
        CodeLang::Json => JSON.get_or_init(|| {
            configure(
                HighlightConfiguration::new(
                    tree_sitter_json::LANGUAGE.into(),
                    "json",
                    tree_sitter_json::HIGHLIGHTS_QUERY,
                    "",
                    "",
                )
                .expect("bundled json highlight query must be valid"),
            )
        }),
    }
}

/// Highlight an entire code string, returning sorted non-overlapping byte spans.
pub fn highlight_code(lang: CodeLang, source: &str) -> Vec<CodeSpan> {
    if source.is_empty() {
        return Vec::new();
    }

    let config = config_for(lang);
    let mut highlighter = Highlighter::new();
    let mut spans = Vec::new();
    let mut stack: Vec<CodeTokenKind> = Vec::new();

    if let Ok(events) = highlighter.highlight(config, source.as_bytes(), None, |_| None) {
        for event in events.flatten() {
            match event {
                HighlightEvent::HighlightStart(hl) => {
                    if let Some(kind) = highlight_index_to_kind(hl.0) {
                        stack.push(kind);
                    }
                }
                HighlightEvent::HighlightEnd => {
                    stack.pop();
                }
                HighlightEvent::Source { start, end } => {
                    if start < end
                        && let Some(&kind) = stack.last()
                    {
                        push_merged_span(&mut spans, start..end, kind);
                    }
                }
            }
        }
    }

    if lang == CodeLang::Shell {
        apply_shell_line_markers(source, &mut spans);
    }

    spans
}

/// Highlight a code string and slice the resulting spans per `\n`-delimited line.
///
/// Multi-line tokens (such as multi-line strings or block comments) are parsed across
/// the full document first, then split cleanly into line-local byte ranges.
pub fn highlight_code_lines(lang: CodeLang, source: &str) -> Vec<Vec<CodeSpan>> {
    if source.is_empty() {
        return Vec::new();
    }

    let doc_spans = highlight_code(lang, source);
    let mut result = Vec::new();
    let mut span_idx = 0;
    let mut line_start = 0;

    for line in source.split('\n') {
        let line_end = line_start + line.len();
        let mut line_spans = Vec::new();

        while span_idx < doc_spans.len() && doc_spans[span_idx].range.end <= line_start {
            span_idx += 1;
        }

        let mut i = span_idx;
        while i < doc_spans.len() && doc_spans[i].range.start < line_end {
            let span = &doc_spans[i];
            let clamped_start = span.range.start.max(line_start) - line_start;
            let clamped_end = span.range.end.min(line_end) - line_start;
            if clamped_start < clamped_end {
                push_merged_span(&mut line_spans, clamped_start..clamped_end, span.kind);
            }
            i += 1;
        }

        result.push(line_spans);
        line_start = line_end + 1;
    }

    result
}

fn push_merged_span(spans: &mut Vec<CodeSpan>, range: Range<usize>, kind: CodeTokenKind) {
    if let Some(last) = spans.last_mut()
        && last.kind == kind
        && last.range.end == range.start
    {
        last.range.end = range.end;
        return;
    }
    spans.push(CodeSpan { range, kind });
}

/// Overlay shell-specific line-leading markers (`$`, `●`, `✓`) onto highlighted spans.
fn apply_shell_line_markers(source: &str, spans: &mut Vec<CodeSpan>) {
    let mut overrides = Vec::new();
    let mut line_start = 0;

    for line in source.split('\n') {
        let trimmed_offset = line.len() - line.trim_start().len();
        let rest = &line[trimmed_offset..];
        if let Some(first_char) = rest.chars().next() {
            let marker_kind = match first_char {
                '$' => Some(CodeTokenKind::ShellPrompt),
                '●' | '✓' => Some(CodeTokenKind::ShellStatus),
                _ => None,
            };
            if let Some(kind) = marker_kind {
                let start = line_start + trimmed_offset;
                let end = start + first_char.len_utf8();
                overrides.push(CodeSpan {
                    range: start..end,
                    kind,
                });
            }
        }
        line_start += line.len() + 1;
    }

    if overrides.is_empty() {
        return;
    }

    // Remove or clip any Tree-sitter spans overlapping the leading markers, then merge.
    let mut filtered = Vec::with_capacity(spans.len() + overrides.len());
    for span in spans.drain(..) {
        let mut fragments = vec![span.range];
        for ov in &overrides {
            let mut next = Vec::with_capacity(fragments.len());
            for frag in fragments {
                if frag.end <= ov.range.start || frag.start >= ov.range.end {
                    next.push(frag);
                } else {
                    if frag.start < ov.range.start {
                        next.push(frag.start..ov.range.start);
                    }
                    if ov.range.end < frag.end {
                        next.push(ov.range.end..frag.end);
                    }
                }
            }
            fragments = next;
        }
        for frag in fragments {
            filtered.push(CodeSpan {
                range: frag,
                kind: span.kind,
            });
        }
    }

    filtered.extend(overrides);
    filtered.sort_by_key(|s| s.range.start);
    *spans = filtered;
}

// =============================================================================
// Inline text-card markup (`**bold**`, `*italic*`, `~~strike~~`, `==mark==`,
// `` `inline code` ``, `[label](url)`, and bare `https://` / `http://` URLs)
// =============================================================================

/// Supported inline styles inside text-card body and list items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InlineStyle {
    Bold,
    Italic,
    Strikethrough,
    Highlight,
    Code,
    /// Explicit Markdown link `[label](url)` rendered as flowing underlined text.
    Link,
    /// Auto-linked bare URL (`https://...` / `http://...`) shortened and rendered as a compact pill.
    BareLink,
}

/// A styled byte range inside [`InlineText::text`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineSpan {
    pub range: Range<usize>,
    pub style: InlineStyle,
    /// Validated target URL (`http://`, `https://`, or `mailto:`) for `Link` and `BareLink`.
    pub url: Option<String>,
}

/// Plain text stripped of recognized markers plus its styled byte spans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineText {
    pub text: String,
    pub spans: Vec<InlineSpan>,
}

/// Validate that a link target uses a safe browser-openable scheme (`http://`, `https://`, `mailto:`).
pub fn is_safe_link_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    (lower.starts_with("https://") && trimmed.len() > 8)
        || (lower.starts_with("http://") && trimmed.len() > 7)
        || (lower.starts_with("mailto:") && trimmed.len() > 7)
}

/// Parse inline Markdown markup without nesting; unknown or unclosed syntax stays verbatim.
pub fn parse_inline_markup(input: &str) -> InlineText {
    let mut text = String::with_capacity(input.len());
    let mut spans = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        // 1. Inline code: `` `...` ``
        if bytes[i] == b'`'
            && let Some(rel_end) = input[i + 1..].find('`')
            && rel_end > 0
        {
            let content = &input[i + 1..i + 1 + rel_end];
            let start = text.len();
            text.push_str(content);
            let end = text.len();
            spans.push(InlineSpan {
                range: start..end,
                style: InlineStyle::Code,
                url: None,
            });
            i += rel_end + 2;
            continue;
        }

        // 2. Markdown link: `[label](https://...)`
        if bytes[i] == b'['
            && let Some((label, url, consumed)) = parse_markdown_link(&input[i..])
        {
            let start = text.len();
            text.push_str(label);
            let end = text.len();
            spans.push(InlineSpan {
                range: start..end,
                style: InlineStyle::Link,
                url: Some(url.to_string()),
            });
            i += consumed;
            continue;
        }

        // 3. Bold: `**...**`
        if bytes[i] == b'*'
            && i + 1 < bytes.len()
            && bytes[i + 1] == b'*'
            && let Some(rel_end) = input[i + 2..].find("**")
            && rel_end > 0
        {
            let content = &input[i + 2..i + 2 + rel_end];
            let start = text.len();
            text.push_str(content);
            let end = text.len();
            spans.push(InlineSpan {
                range: start..end,
                style: InlineStyle::Bold,
                url: None,
            });
            i += rel_end + 4;
            continue;
        }

        // 4. Strikethrough: `~~...~~`
        if bytes[i] == b'~'
            && i + 1 < bytes.len()
            && bytes[i + 1] == b'~'
            && let Some(rel_end) = input[i + 2..].find("~~")
            && rel_end > 0
        {
            let content = &input[i + 2..i + 2 + rel_end];
            let start = text.len();
            text.push_str(content);
            let end = text.len();
            spans.push(InlineSpan {
                range: start..end,
                style: InlineStyle::Strikethrough,
                url: None,
            });
            i += rel_end + 4;
            continue;
        }

        // 5. Highlight marker: `==...==`
        if bytes[i] == b'='
            && i + 1 < bytes.len()
            && bytes[i + 1] == b'='
            && let Some(rel_end) = input[i + 2..].find("==")
            && rel_end > 0
        {
            let content = &input[i + 2..i + 2 + rel_end];
            let start = text.len();
            text.push_str(content);
            let end = text.len();
            spans.push(InlineSpan {
                range: start..end,
                style: InlineStyle::Highlight,
                url: None,
            });
            i += rel_end + 4;
            continue;
        }

        // 6. Italic: `*...*` (single asterisk, non-empty, not flanked by inner whitespace/newline)
        if bytes[i] == b'*'
            && i + 1 < bytes.len()
            && bytes[i + 1] != b'*'
            && !input[i + 1..].starts_with(char::is_whitespace)
            && let Some(rel_end) = find_closing_italic(&input[i + 1..])
        {
            let content = &input[i + 1..i + 1 + rel_end];
            let start = text.len();
            text.push_str(content);
            let end = text.len();
            spans.push(InlineSpan {
                range: start..end,
                style: InlineStyle::Italic,
                url: None,
            });
            i += rel_end + 2;
            continue;
        }

        // 7. Bare URL auto-link: `https://...` or `http://...` (shortened cleanly for display)
        if (input[i..].starts_with("https://") || input[i..].starts_with("http://"))
            && let Some(url_len) = scan_bare_url_len(&input[i..])
        {
            let url = &input[i..i + url_len];
            let display = format_bare_url_display(url);
            let start = text.len();
            text.push_str(&display);
            let end = text.len();
            spans.push(InlineSpan {
                range: start..end,
                style: InlineStyle::BareLink,
                url: Some(url.to_string()),
            });
            i += url_len;
            continue;
        }

        let ch = input[i..].chars().next().unwrap();
        text.push(ch);
        i += ch.len_utf8();
    }

    InlineText { text, spans }
}

/// Maximum visual column budget for a shortened bare URL pill (`ASCII = 1`, non-ASCII = `2`).
const BARE_URL_MAX_COLS: usize = 32;

/// Format a bare `http://` / `https://` URL into a compact, human-readable pill label
/// (stripping scheme, `www.`, query/fragment tracking noise, and opaque trailing IDs).
///
/// The original URL is preserved untouched in [`InlineSpan::url`] for clicking and editing.
pub fn format_bare_url_display(url: &str) -> String {
    let trimmed = url.trim();
    let without_scheme = if trimmed.len() >= 8 && trimmed[..8].eq_ignore_ascii_case("https://") {
        &trimmed[8..]
    } else if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("http://") {
        &trimmed[7..]
    } else {
        trimmed
    };

    // Strip `?query` and `#fragment` tracking parameters, plus trailing slashes.
    let no_query = without_scheme
        .split(['?', '#'])
        .next()
        .unwrap_or(without_scheme)
        .trim_end_matches('/');

    let (raw_host, raw_path) = match no_query.find('/') {
        Some(slash) => (&no_query[..slash], &no_query[slash + 1..]),
        None => (no_query, ""),
    };

    let host = if raw_host.len() > 4 && raw_host[..4].eq_ignore_ascii_case("www.") {
        &raw_host[4..]
    } else {
        raw_host
    };
    if host.is_empty() {
        return truncate_display_cols(trimmed, BARE_URL_MAX_COLS);
    }
    if raw_path.is_empty() {
        return truncate_display_cols(host, BARE_URL_MAX_COLS);
    }

    let segments: Vec<String> = raw_path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(clean_url_segment)
        .collect();
    if segments.is_empty() {
        return truncate_display_cols(host, BARE_URL_MAX_COLS);
    }

    let mut kept: Vec<&str> = Vec::with_capacity(2);
    for (idx, seg) in segments.iter().enumerate() {
        if kept.len() >= 2 {
            break;
        }
        if is_opaque_url_segment(seg) {
            break;
        }
        if is_route_wrapper_segment(seg) {
            let next_readable = segments
                .get(idx + 1)
                .is_some_and(|n| !is_opaque_url_segment(n) && !is_route_wrapper_segment(n));
            // Drop generic wrappers like `/watch`, `/status/<id>`, `/explore/<hex>`, `/s/<token>`.
            if !kept.is_empty() || !next_readable {
                break;
            }
        }
        kept.push(seg.as_str());
    }

    if kept.is_empty() {
        return truncate_display_cols(host, BARE_URL_MAX_COLS);
    }

    let first_candidate = format!("{host}/{}", kept[0]);
    if display_cols(&first_candidate) > BARE_URL_MAX_COLS {
        return if display_cols(host) >= BARE_URL_MAX_COLS.saturating_sub(4) {
            truncate_display_cols(host, BARE_URL_MAX_COLS)
        } else {
            truncate_display_cols(&first_candidate, BARE_URL_MAX_COLS)
        };
    }

    if kept.len() >= 2 {
        let second_candidate = format!("{first_candidate}/{}", kept[1]);
        if display_cols(&second_candidate) <= BARE_URL_MAX_COLS {
            return second_candidate;
        }
    }

    first_candidate
}

/// If `pasted` is a safe browser-openable URL and `selection` highlights a non-empty single-line
/// label inside a Markdown card, return a `[label](url)` replacement that preserves surrounding
/// whitespace and any leading line-level Markdown syntax prefix (`- `, `1. `, `- [ ] `, `# `, etc.).
pub fn format_markdown_link_paste(
    content: &str,
    selection: Range<usize>,
    pasted: &str,
) -> Option<String> {
    let start = selection.start.min(content.len());
    let end = selection.end.min(content.len());
    if start >= end || !content.is_char_boundary(start) || !content.is_char_boundary(end) {
        return None;
    }

    let url = pasted.trim();
    if !is_safe_link_url(url) || !has_balanced_parens(url) {
        return None;
    }

    let selected = &content[start..end];
    if selected.contains('\n') || selected.contains('\r') {
        return None;
    }

    // When the selection starts at column 0 of a line (e.g. double-clicking a list item), keep
    // the Markdown block prefix outside the link brackets so list/heading formatting stays intact.
    let at_line_start = start == 0 || content.as_bytes()[start - 1] == b'\n';
    let line_prefix_len = if at_line_start {
        match classify_markdown_line(selected) {
            MarkdownLineKind::Tag { prefix_len }
            | MarkdownLineKind::Heading1 { prefix_len }
            | MarkdownLineKind::Heading2 { prefix_len }
            | MarkdownLineKind::Heading3 { prefix_len }
            | MarkdownLineKind::Bullet { prefix_len, .. }
            | MarkdownLineKind::Ordered { prefix_len, .. }
            | MarkdownLineKind::Checklist { prefix_len, .. } => prefix_len.min(selected.len()),
            MarkdownLineKind::Divider | MarkdownLineKind::TableRow | MarkdownLineKind::Body => 0,
        }
    } else {
        0
    };

    let syntax_prefix = &selected[..line_prefix_len];
    let body = &selected[line_prefix_len..];
    let lead_ws_len = body.len() - body.trim_start().len();
    let lead_ws = &body[..lead_ws_len];
    let after_lead = &body[lead_ws_len..];
    let label = after_lead.trim_end();
    let trail_ws = &after_lead[label.len()..];

    if label.is_empty()
        || label.contains('[')
        || label.contains(']')
        || is_safe_link_url(label)
    {
        return None;
    }

    Some(format!("{syntax_prefix}{lead_ws}[{label}]({url}){trail_ws}"))
}

fn clean_url_segment(seg: &str) -> String {
    let decoded = percent_decode_utf8(seg);
    // Strip trailing 32-hex Notion-style page IDs (e.g. `My-Doc-9f8e7d6c5b4a...` -> `My-Doc`).
    if let Some((prefix, tail)) = decoded.rsplit_once('-')
        && !prefix.is_empty()
        && tail.len() == 32
        && tail.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return prefix.to_string();
    }
    decoded
}

fn percent_decode_utf8(input: &str) -> String {
    if !input.as_bytes().contains(&b'%') {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn is_opaque_url_segment(seg: &str) -> bool {
    let len = seg.len();
    if len == 0 || !seg.is_ascii() {
        return false;
    }
    // Pure long numeric ID (e.g. tweet/post ID `2105476872884924483`).
    if len >= 6 && seg.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    // Long hex hash or UUID (e.g. `65a1b2c3d4e5f67890123456`).
    if len >= 12
        && seg.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
        && seg.bytes().any(|b| b.is_ascii_digit())
    {
        return true;
    }
    // Long opaque random token (e.g. base64url / WeChat `/s/AbCdEf...`).
    if len >= 16
        && seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        let has_digit = seg.bytes().any(|b| b.is_ascii_digit());
        let has_upper = seg.bytes().any(|b| b.is_ascii_uppercase());
        let has_lower = seg.bytes().any(|b| b.is_ascii_lowercase());
        let has_hyphen = seg.as_bytes().contains(&b'-');
        if (has_digit && (has_upper || has_lower) && !has_hyphen)
            || (len >= 18 && has_upper && has_lower && !has_hyphen)
        {
            return true;
        }
    }
    false
}

fn is_route_wrapper_segment(seg: &str) -> bool {
    matches!(
        seg.to_ascii_lowercase().as_str(),
        "status"
            | "statuses"
            | "watch"
            | "explore"
            | "s"
            | "p"
            | "dp"
            | "item"
            | "detail"
            | "article"
            | "post"
            | "posts"
            | "share"
            | "redirect"
            | "i"
    )
}

fn display_cols(s: &str) -> usize {
    s.chars().map(|ch| if ch.is_ascii() { 1 } else { 2 }).sum()
}

fn truncate_display_cols(s: &str, max_cols: usize) -> String {
    if display_cols(s) <= max_cols {
        return s.to_string();
    }
    let budget = max_cols.saturating_sub(1);
    let mut out = String::with_capacity(s.len());
    let mut cols = 0;
    for ch in s.chars() {
        let w = if ch.is_ascii() { 1 } else { 2 };
        if cols + w > budget {
            break;
        }
        out.push(ch);
        cols += w;
    }
    out.push('…');
    out
}

fn has_balanced_parens(s: &str) -> bool {
    let mut depth = 0i32;
    for b in s.bytes() {
        match b {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

fn parse_markdown_link(s: &str) -> Option<(&str, &str, usize)> {
    debug_assert!(s.starts_with('['));
    let close_bracket = s[1..].find(']')? + 1;
    let label = &s[1..close_bracket];
    if label.is_empty() || label.contains('\n') || label.contains('[') {
        return None;
    }
    let after = &s[close_bracket + 1..];
    if !after.starts_with('(') {
        return None;
    }
    // Support balanced parentheses inside URLs such as Wikipedia links.
    let mut depth = 0usize;
    let mut close_paren = None;
    for (idx, ch) in after.char_indices().skip(1) {
        match ch {
            '\n' | '\r' => return None,
            '(' => depth += 1,
            ')' => {
                if depth == 0 {
                    close_paren = Some(idx);
                    break;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    let close_paren = close_paren?;
    let raw_url = after[1..close_paren].trim();
    if !is_safe_link_url(raw_url) {
        return None;
    }
    let consumed = close_bracket + 1 + close_paren + 1;
    Some((label, raw_url, consumed))
}

fn find_closing_italic(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            return None;
        }
        if bytes[i] == b'*' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                i += 2;
                continue;
            }
            if i > 0 && !rest[..i].ends_with(char::is_whitespace) {
                return Some(i);
            }
            return None;
        }
        i += rest[i..].chars().next()?.len_utf8();
    }
    None
}

fn scan_bare_url_len(s: &str) -> Option<usize> {
    let mut end = 0;
    for (idx, ch) in s.char_indices() {
        if ch.is_whitespace()
            || matches!(
                ch,
                '<' | '>'
                    | '"'
                    | '\''
                    | '`'
                    | '，'
                    | '。'
                    | '；'
                    | '！'
                    | '？'
                    | '、'
                    | '（'
                    | '）'
                    | '【'
                    | '】'
                    | '《'
                    | '》'
                    | '「'
                    | '」'
                    | '『'
                    | '』'
            )
        {
            break;
        }
        end = idx + ch.len_utf8();
    }
    // Trim common sentence-ending ASCII punctuation while preserving balanced parentheses in URLs.
    while end > 0 {
        let candidate = &s[..end];
        let last = candidate.chars().next_back()?;
        let trim = match last {
            '.' | ',' | ';' | '!' | '?' | ':' => true,
            ')' => candidate.matches(')').count() > candidate.matches('(').count(),
            ']' => candidate.matches(']').count() > candidate.matches('[').count(),
            _ => false,
        };
        if trim {
            end -= last.len_utf8();
        } else {
            break;
        }
    }
    let url = &s[..end];
    is_safe_link_url(url).then_some(end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NodeContent;
    use crate::model::sample::{sample_board, sample_node_id};

    fn token_texts<'a>(source: &'a str, spans: &[CodeSpan], kind: CodeTokenKind) -> Vec<&'a str> {
        spans
            .iter()
            .filter(|s| s.kind == kind)
            .map(|s| &source[s.range.clone()])
            .collect()
    }

    #[test]
    fn highlights_sample_python_code() {
        let board = sample_board();
        let NodeContent::Code { lang, code, .. } = &board.node(sample_node_id(7)).unwrap().content
        else {
            panic!("expected code node");
        };

        let spans = highlight_code(*lang, code);
        let keywords = token_texts(code, &spans, CodeTokenKind::Keyword);
        let functions = token_texts(code, &spans, CodeTokenKind::Function);
        let comments = token_texts(code, &spans, CodeTokenKind::Comment);

        assert!(keywords.contains(&"def"));
        assert!(keywords.contains(&"while"));
        assert!(keywords.contains(&"True"));
        assert!(keywords.contains(&"if"));
        assert!(keywords.contains(&"return"));
        assert!(functions.contains(&"run_agent"));
        assert!(functions.contains(&"think"));
        assert!(functions.contains(&"run"));
        assert!(functions.contains(&"append"));
        assert_eq!(comments, vec!["# 思考", "# 行动", "# 观察"]);

        let lines = highlight_code_lines(*lang, code);
        assert_eq!(lines.len(), 8);
    }

    #[test]
    fn highlights_sample_typescript_code() {
        let board = sample_board();
        let NodeContent::Code { lang, code, .. } = &board.node(sample_node_id(9)).unwrap().content
        else {
            panic!("expected code node");
        };

        let spans = highlight_code(*lang, code);
        let keywords = token_texts(code, &spans, CodeTokenKind::Keyword);
        let strings = token_texts(code, &spans, CodeTokenKind::String);

        assert!(keywords.contains(&"const"));
        assert!(strings.contains(&"\"search_web\""));
        assert!(strings.contains(&"\"搜索网页\""));
        assert!(strings.contains(&"\"string\""));
    }

    #[test]
    fn highlights_sample_shell_markers_and_strings() {
        let board = sample_board();
        let NodeContent::Code { lang, code, .. } = &board.node(sample_node_id(8)).unwrap().content
        else {
            panic!("expected code node");
        };

        let lines = highlight_code_lines(*lang, code);
        assert_eq!(lines.len(), 4);

        let raw_lines: Vec<&str> = code.split('\n').collect();
        // Line 0: `$` prompt + quoted string.
        assert_eq!(
            token_texts(raw_lines[0], &lines[0], CodeTokenKind::ShellPrompt),
            vec!["$"]
        );
        assert!(
            token_texts(raw_lines[0], &lines[0], CodeTokenKind::String)
                .iter()
                .any(|s| s.contains("修复登录页的报错"))
        );

        // Lines 1..=3: leading `●`, `●`, `✓`.
        assert_eq!(
            token_texts(raw_lines[1], &lines[1], CodeTokenKind::ShellStatus),
            vec!["●"]
        );
        assert_eq!(
            token_texts(raw_lines[2], &lines[2], CodeTokenKind::ShellStatus),
            vec!["●"]
        );
        assert_eq!(
            token_texts(raw_lines[3], &lines[3], CodeTokenKind::ShellStatus),
            vec!["✓"]
        );
    }

    #[test]
    fn highlights_rust_javascript_and_json() {
        let rust_src = "pub fn add(a: i32) -> i32 { /* sum */ a }";
        let rust_spans = highlight_code(CodeLang::Rust, rust_src);
        assert!(token_texts(rust_src, &rust_spans, CodeTokenKind::Keyword).contains(&"fn"));
        assert!(token_texts(rust_src, &rust_spans, CodeTokenKind::Function).contains(&"add"));
        assert!(token_texts(rust_src, &rust_spans, CodeTokenKind::Comment).contains(&"/* sum */"));

        let js_src = "export function greet() { return \"hi\"; } // ok";
        let js_spans = highlight_code(CodeLang::JavaScript, js_src);
        assert!(token_texts(js_src, &js_spans, CodeTokenKind::Keyword).contains(&"function"));
        assert!(token_texts(js_src, &js_spans, CodeTokenKind::String).contains(&"\"hi\""));
        assert!(token_texts(js_src, &js_spans, CodeTokenKind::Comment).contains(&"// ok"));

        let json_src = r#"{ "ok": true, "msg": "hello", "empty": null }"#;
        let json_spans = highlight_code(CodeLang::Json, json_src);
        assert!(token_texts(json_src, &json_spans, CodeTokenKind::Keyword).contains(&"true"));
        assert!(token_texts(json_src, &json_spans, CodeTokenKind::Keyword).contains(&"null"));
        assert!(token_texts(json_src, &json_spans, CodeTokenKind::String).contains(&"\"hello\""));
    }

    #[test]
    fn parses_inline_bold_italic_strike_mark_code_and_links() {
        let parsed = parse_inline_markup(
            "模型通过 `tool_use` 调用**外部能力**，见 [文档](https://telluma.app) 与 https://example.com/a(b)。",
        );
        assert_eq!(
            parsed.text,
            "模型通过 tool_use 调用外部能力，见 文档 与 example.com/a(b)。"
        );
        assert_eq!(parsed.spans.len(), 4);
        assert_eq!(&parsed.text[parsed.spans[0].range.clone()], "tool_use");
        assert_eq!(parsed.spans[0].style, InlineStyle::Code);
        assert_eq!(&parsed.text[parsed.spans[1].range.clone()], "外部能力");
        assert_eq!(parsed.spans[1].style, InlineStyle::Bold);
        assert_eq!(&parsed.text[parsed.spans[2].range.clone()], "文档");
        assert_eq!(parsed.spans[2].style, InlineStyle::Link);
        assert_eq!(parsed.spans[2].url.as_deref(), Some("https://telluma.app"));
        assert_eq!(
            &parsed.text[parsed.spans[3].range.clone()],
            "example.com/a(b)"
        );
        assert_eq!(parsed.spans[3].style, InlineStyle::BareLink);
        assert_eq!(
            parsed.spans[3].url.as_deref(),
            Some("https://example.com/a(b)")
        );

        let rich = parse_inline_markup(
            "*斜体* ~~旧方案~~ ==核心结论== `**not bold**` [bad](javascript:alert(1)) **未闭合",
        );
        assert_eq!(
            rich.text,
            "斜体 旧方案 核心结论 **not bold** [bad](javascript:alert(1)) **未闭合"
        );
        assert_eq!(rich.spans.len(), 4);
        assert_eq!(rich.spans[0].style, InlineStyle::Italic);
        assert_eq!(&rich.text[rich.spans[0].range.clone()], "斜体");
        assert_eq!(rich.spans[1].style, InlineStyle::Strikethrough);
        assert_eq!(&rich.text[rich.spans[1].range.clone()], "旧方案");
        assert_eq!(rich.spans[2].style, InlineStyle::Highlight);
        assert_eq!(&rich.text[rich.spans[2].range.clone()], "核心结论");
        assert_eq!(rich.spans[3].style, InlineStyle::Code);
        assert_eq!(&rich.text[rich.spans[3].range.clone()], "**not bold**");

        // Balanced parentheses inside explicit Markdown link URLs.
        let wiki = parse_inline_markup("[Rust](https://en.wikipedia.org/wiki/Rust_(programming_language))");
        assert_eq!(wiki.text, "Rust");
        assert_eq!(wiki.spans.len(), 1);
        assert_eq!(wiki.spans[0].style, InlineStyle::Link);
        assert_eq!(
            wiki.spans[0].url.as_deref(),
            Some("https://en.wikipedia.org/wiki/Rust_(programming_language)")
        );
    }

    #[test]
    fn shortens_bare_urls_cleanly_for_pill_display() {
        assert_eq!(
            format_bare_url_display(
                "https://x.com/RayAlwaysDay1/status/2105476872884924483?a=47AEMtbxmNckZNVmcus&s=20"
            ),
            "x.com/RayAlwaysDay1"
        );
        assert_eq!(
            format_bare_url_display("https://github.com/zed-industries/zed/pull/12345"),
            "github.com/zed-industries/zed"
        );
        assert_eq!(
            format_bare_url_display("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s"),
            "youtube.com"
        );
        assert_eq!(
            format_bare_url_display("https://www.youtube.com/@mkbhd"),
            "youtube.com/@mkbhd"
        );
        assert_eq!(
            format_bare_url_display(
                "https://www.xiaohongshu.com/explore/65a1b2c3d4e5f67890123456?xsec_token=abc"
            ),
            "xiaohongshu.com"
        );
        assert_eq!(
            format_bare_url_display("https://mp.weixin.qq.com/s/AbCdEfGhIjKlMnOpQrStUv"),
            "mp.weixin.qq.com"
        );
        assert_eq!(
            format_bare_url_display("https://www.pirateship.com/rates/"),
            "pirateship.com/rates"
        );
        assert_eq!(
            format_bare_url_display("https://zh.wikipedia.org/wiki/%E4%BA%BA%E5%B7%A5%E6%99%BA%E8%83%BD"),
            "zh.wikipedia.org/wiki/人工智能"
        );
        assert_eq!(
            format_bare_url_display(
                "https://www.notion.so/My-Awesome-Doc-9f8e7d6c5b4a32109f8e7d6c5b4a3210"
            ),
            "notion.so/My-Awesome-Doc"
        );
        assert_eq!(
            format_bare_url_display(
                "https://example.com/very-long-blog-post-slug-that-goes-on-forever"
            ),
            "example.com/very-long-blog-post…"
        );
    }

    #[test]
    fn formats_markdown_link_paste_on_selected_text_safely() {
        let line = "- 自己打单教程";
        // Selecting label text inside a bullet wraps cleanly.
        assert_eq!(
            format_markdown_link_paste(line, 2..line.len(), "https://x.com/RayAlwaysDay1/status/1"),
            Some("[自己打单教程](https://x.com/RayAlwaysDay1/status/1)".into())
        );
        // Double-clicking the whole bullet line preserves the `- ` marker outside `[...]`.
        assert_eq!(
            format_markdown_link_paste(line, 0..line.len(), " https://x.com/a "),
            Some("- [自己打单教程](https://x.com/a)".into())
        );
        // Preserves surrounding whitespace.
        let para = "详见 教程 说明";
        assert_eq!(
            format_markdown_link_paste(para, 6..14, "https://telluma.app"),
            Some(" [教程](https://telluma.app) ".into())
        );
        // Rejects empty selection, already-URL selection, existing Markdown link, multiline, and non-URL paste.
        assert_eq!(format_markdown_link_paste(line, 2..2, "https://x.com"), None);
        assert_eq!(
            format_markdown_link_paste("https://old.com", 0..15, "https://new.com"),
            None
        );
        assert_eq!(
            format_markdown_link_paste("[旧](https://old.com)", 0..23, "https://new.com"),
            None
        );
        assert_eq!(
            format_markdown_link_paste("a\nb", 0..3, "https://x.com"),
            None
        );
        assert_eq!(format_markdown_link_paste(line, 2..line.len(), "普通文本"), None);
    }
}
