//! Tree-sitter syntax highlighting and inline text-card markup parsing (no GPUI dependency).
//!
//! Both APIs output byte ranges ready to map directly onto GPUI `StyledText::with_highlights`.

use std::ops::Range;
use std::sync::OnceLock;

use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

use crate::model::CodeLang;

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
    Link,
}

/// A styled byte range inside [`InlineText::text`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineSpan {
    pub range: Range<usize>,
    pub style: InlineStyle,
    /// Validated target URL (`http://`, `https://`, or `mailto:`) when `style == InlineStyle::Link`.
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

        // 7. Bare URL auto-link: `https://...` or `http://...`
        if (input[i..].starts_with("https://") || input[i..].starts_with("http://"))
            && let Some(url_len) = scan_bare_url_len(&input[i..])
        {
            let url = &input[i..i + url_len];
            let start = text.len();
            text.push_str(url);
            let end = text.len();
            spans.push(InlineSpan {
                range: start..end,
                style: InlineStyle::Link,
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
    let close_paren = after[1..].find(')')? + 1;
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
            "模型通过 tool_use 调用外部能力，见 文档 与 https://example.com/a(b)。"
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
            "https://example.com/a(b)"
        );
        assert_eq!(parsed.spans[3].style, InlineStyle::Link);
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
    }
}
