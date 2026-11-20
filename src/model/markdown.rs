//! Minimal Markdown parser for `Text` cards (`> tag`, `# H1`, `## H2`, `- ` / `1. ` lists,
//! and plain paragraphs), shared across model queries, Retina card rendering, and live editing.

/// One parsed block inside a `Text` card's Markdown content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownBlock {
    /// `> text` — small eyebrow / kicker tag.
    Tag(String),
    /// `# text` — primary heading (consecutive `# ` lines merge with `\n`).
    Heading1(String),
    /// `## text` — secondary subheading (consecutive `## ` lines merge with `\n`).
    Heading2(String),
    /// Normal body paragraph (consecutive plain lines merge with `\n`).
    Paragraph(String),
    /// `- text` or `* text` — unordered bullet item (revealable via `breaks`).
    BulletItem(String),
    /// `1. text` — ordered numbered item (revealable via `breaks`).
    OrderedItem { number: usize, text: String },
}

/// Live-editing classification for a single raw Markdown line, including the UTF-8 byte length
/// of its syntax prefix (so the live editor can dim `# ` / `> ` or tint `1. ` / `- `).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownLineKind {
    Tag { prefix_len: usize },
    Heading1 { prefix_len: usize },
    Heading2 { prefix_len: usize },
    Bullet { prefix_len: usize },
    Ordered { prefix_len: usize, number: usize },
    Body,
}

/// Classify a single raw line of card Markdown without allocating.
pub fn classify_markdown_line(line: &str) -> MarkdownLineKind {
    let trimmed_start = line.trim_start_matches(' ');
    let leading = line.len() - trimmed_start.len();

    if let Some(rest) = trimmed_start.strip_prefix("## ") {
        let _ = rest;
        return MarkdownLineKind::Heading2 {
            prefix_len: leading + 3,
        };
    }
    if let Some(rest) = trimmed_start.strip_prefix("# ") {
        let _ = rest;
        return MarkdownLineKind::Heading1 {
            prefix_len: leading + 2,
        };
    }
    if let Some(rest) = trimmed_start.strip_prefix("> ") {
        let _ = rest;
        return MarkdownLineKind::Tag {
            prefix_len: leading + 2,
        };
    }
    if trimmed_start == ">" {
        return MarkdownLineKind::Tag {
            prefix_len: leading + 1,
        };
    }
    if trimmed_start.starts_with("- ") || trimmed_start.starts_with("* ") {
        return MarkdownLineKind::Bullet {
            prefix_len: leading + 2,
        };
    }
    if let Some((num, prefix_bytes)) = parse_ordered_prefix(trimmed_start) {
        return MarkdownLineKind::Ordered {
            prefix_len: leading + prefix_bytes,
            number: num,
        };
    }

    MarkdownLineKind::Body
}

/// Parse `<digits>. ` at the start of `s`, returning `(number, byte_len_of_prefix)`.
fn parse_ordered_prefix(s: &str) -> Option<(usize, usize)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 || i + 2 > bytes.len() || bytes[i] != b'.' || bytes[i + 1] != b' ' {
        return None;
    }
    let number: usize = s[..i].parse().ok()?;
    Some((number, i + 2))
}

/// Parse a card's raw Markdown string into structured renderable [`MarkdownBlock`]s.
pub fn parse_card_markdown(md: &str) -> Vec<MarkdownBlock> {
    let mut blocks: Vec<MarkdownBlock> = Vec::new();

    for raw_line in md.split('\n') {
        let line = raw_line.trim_end_matches('\r');
        if line.trim().is_empty() {
            // Blank line breaks paragraph / heading merging; emit a sentinel only implicitly via
            // checking a flag.
            blocks.push(MarkdownBlock::Paragraph(String::new()));
            continue;
        }

        match classify_markdown_line(line) {
            MarkdownLineKind::Tag { prefix_len } => {
                let text = line[prefix_len..].trim();
                if !text.is_empty() {
                    blocks.push(MarkdownBlock::Tag(text.to_string()));
                }
            }
            MarkdownLineKind::Heading1 { prefix_len } => {
                let text = line[prefix_len..].trim();
                if !text.is_empty() {
                    if let Some(MarkdownBlock::Heading1(prev)) = blocks.last_mut() {
                        prev.push('\n');
                        prev.push_str(text);
                    } else {
                        blocks.push(MarkdownBlock::Heading1(text.to_string()));
                    }
                }
            }
            MarkdownLineKind::Heading2 { prefix_len } => {
                let text = line[prefix_len..].trim();
                if !text.is_empty() {
                    if let Some(MarkdownBlock::Heading2(prev)) = blocks.last_mut() {
                        prev.push('\n');
                        prev.push_str(text);
                    } else {
                        blocks.push(MarkdownBlock::Heading2(text.to_string()));
                    }
                }
            }
            MarkdownLineKind::Bullet { prefix_len } => {
                let text = line[prefix_len..].trim();
                blocks.push(MarkdownBlock::BulletItem(text.to_string()));
            }
            MarkdownLineKind::Ordered { prefix_len, number } => {
                let text = line[prefix_len..].trim();
                blocks.push(MarkdownBlock::OrderedItem {
                    number,
                    text: text.to_string(),
                });
            }
            MarkdownLineKind::Body => {
                let text = line.trim();
                if let Some(MarkdownBlock::Paragraph(prev)) = blocks.last_mut()
                    && !prev.is_empty()
                {
                    prev.push('\n');
                    prev.push_str(text);
                } else {
                    blocks.push(MarkdownBlock::Paragraph(text.to_string()));
                }
            }
        }
    }

    // Strip blank-line sentinels.
    blocks.retain(|b| !matches!(b, MarkdownBlock::Paragraph(s) if s.is_empty()));
    blocks
}

/// Count revealable list items (`- ` / `* ` / `1. `) inside a Markdown card.
pub fn markdown_list_item_count(md: &str) -> usize {
    parse_card_markdown(md)
        .iter()
        .filter(|b| {
            matches!(
                b,
                MarkdownBlock::BulletItem(_) | MarkdownBlock::OrderedItem { .. }
            )
        })
        .count()
}

/// Extract a clean display name for the playback-order panel from a Markdown card.
///
/// Prefers the first `# ` heading, then `## `, then the first non-tag line, then any non-empty line.
pub fn markdown_display_name(md: &str) -> String {
    let mut first_h2: Option<&str> = None;
    let mut first_non_tag: Option<&str> = None;
    let mut first_any: Option<&str> = None;

    for raw in md.split('\n') {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        match classify_markdown_line(line) {
            MarkdownLineKind::Heading1 { prefix_len } => {
                let t = line[prefix_len..].trim();
                if !t.is_empty() {
                    return t.to_string();
                }
            }
            MarkdownLineKind::Heading2 { prefix_len } => {
                let t = line[prefix_len..].trim();
                if !t.is_empty() && first_h2.is_none() {
                    first_h2 = Some(t);
                }
            }
            MarkdownLineKind::Tag { prefix_len } => {
                let t = line[prefix_len..].trim();
                if !t.is_empty() && first_any.is_none() {
                    first_any = Some(t);
                }
            }
            MarkdownLineKind::Bullet { prefix_len }
            | MarkdownLineKind::Ordered { prefix_len, .. } => {
                let t = line[prefix_len..].trim();
                if !t.is_empty() {
                    if first_non_tag.is_none() {
                        first_non_tag = Some(t);
                    }
                    if first_any.is_none() {
                        first_any = Some(t);
                    }
                }
            }
            MarkdownLineKind::Body => {
                if first_non_tag.is_none() {
                    first_non_tag = Some(line);
                }
                if first_any.is_none() {
                    first_any = Some(line);
                }
            }
        }
    }

    first_h2
        .or(first_non_tag)
        .or(first_any)
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headings_tags_paragraphs_and_lists_cleanly() {
        let md = "\
> 手脚
# 工具负责「做」
模型通过 `tool_use` 调用外部能力：
1. 搜索网页
2. 读写文件
- 补充条目";
        let blocks = parse_card_markdown(md);
        assert_eq!(
            blocks,
            vec![
                MarkdownBlock::Tag("手脚".into()),
                MarkdownBlock::Heading1("工具负责「做」".into()),
                MarkdownBlock::Paragraph("模型通过 `tool_use` 调用外部能力：".into()),
                MarkdownBlock::OrderedItem {
                    number: 1,
                    text: "搜索网页".into(),
                },
                MarkdownBlock::OrderedItem {
                    number: 2,
                    text: "读写文件".into(),
                },
                MarkdownBlock::BulletItem("补充条目".into()),
            ]
        );
        assert_eq!(markdown_list_item_count(md), 3);
        assert_eq!(markdown_display_name(md), "工具负责「做」");
    }

    #[test]
    fn merges_consecutive_h1_and_separates_blank_line_paragraphs() {
        let md = "# 第一行\n# 第二行\n段落一第一句\n段落一第二句\n\n段落二";
        let blocks = parse_card_markdown(md);
        assert_eq!(
            blocks,
            vec![
                MarkdownBlock::Heading1("第一行\n第二行".into()),
                MarkdownBlock::Paragraph("段落一第一句\n段落一第二句".into()),
                MarkdownBlock::Paragraph("段落二".into()),
            ]
        );
        assert_eq!(markdown_display_name(md), "第一行");
    }
}
