//! Minimal Markdown parser for `Text` cards (`> tag`, `# H1`, `## H2`, `- ` / `1. ` lists,
//! `| table |`, and plain paragraphs), shared across model queries, Retina card rendering,
//! HTML export, layout measurement, and live editing.

/// Column horizontal alignment for a Markdown pipe table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableColAlign {
    Left,
    Center,
    Right,
}

/// One parsed block inside a `Text` card's Markdown content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownBlock {
    /// `> text` — small eyebrow / kicker tag.
    Tag(String),
    /// `# text` — primary heading (consecutive `# ` lines merge with `\n`).
    Heading1(String),
    /// `## text` — secondary subheading (consecutive `## ` lines merge with `\n`).
    Heading2(String),
    /// `---` / `***` / `___` — subtle horizontal divider.
    Divider,
    /// `| Col A | Col B |` + `| --- | ---: |` — clean minimalist horizontal-rule table.
    Table {
        headers: Vec<String>,
        alignments: Vec<TableColAlign>,
        rows: Vec<Vec<String>>,
    },
    /// Normal body paragraph (consecutive plain lines merge with `\n`).
    Paragraph(String),
    /// `- text` or `* text` — unordered bullet item.
    BulletItem(String),
    /// `1. text` — ordered numbered item.
    OrderedItem { number: usize, text: String },
    /// `- [ ] text` or `- [x] text` — task checklist item.
    ChecklistItem { checked: bool, text: String },
}

/// Live-editing classification for a single raw Markdown line, including the UTF-8 byte length
/// of its syntax prefix (so the live editor can dim `# ` / `> ` or tint `1. ` / `- `).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownLineKind {
    Tag { prefix_len: usize },
    Heading1 { prefix_len: usize },
    Heading2 { prefix_len: usize },
    Divider,
    TableRow,
    Bullet { prefix_len: usize },
    Ordered { prefix_len: usize, number: usize },
    Checklist { prefix_len: usize, checked: bool },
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
    if is_divider_line(trimmed_start) {
        return MarkdownLineKind::Divider;
    }
    if is_potential_table_line(trimmed_start) {
        return MarkdownLineKind::TableRow;
    }
    if let Some((checked, prefix_bytes)) = parse_checklist_prefix(trimmed_start) {
        return MarkdownLineKind::Checklist {
            prefix_len: leading + prefix_bytes,
            checked,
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

fn is_divider_line(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.len() < 3 {
        return false;
    }
    let first = trimmed.as_bytes()[0];
    matches!(first, b'-' | b'*' | b'_') && trimmed.bytes().all(|b| b == first)
}

fn parse_checklist_prefix(s: &str) -> Option<(bool, usize)> {
    let rest = s.strip_prefix("- ").or_else(|| s.strip_prefix("* "))?;
    if rest.starts_with("[ ] ") {
        return Some((false, 6));
    }
    if rest == "[ ]" {
        return Some((false, 5));
    }
    if rest.starts_with("[x] ") || rest.starts_with("[X] ") {
        return Some((true, 6));
    }
    if rest == "[x]" || rest == "[X]" {
        return Some((true, 5));
    }
    None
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

/// Split a Markdown pipe-table row into trimmed cells (requires at least 2 cells).
fn parse_table_cells(line: &str) -> Option<Vec<String>> {
    let trimmed = line.trim();
    if !trimmed.contains('|') {
        return None;
    }
    let stripped = trimmed
        .strip_prefix('|')
        .unwrap_or(trimmed);
    let stripped = stripped
        .strip_suffix('|')
        .unwrap_or(stripped);
    let cells: Vec<String> = stripped.split('|').map(|c| c.trim().to_string()).collect();
    if cells.len() < 2 {
        return None;
    }
    Some(cells)
}

/// Parse a GFM pipe-table separator row (`| --- | :---: | ---: |`) into column alignments.
fn parse_table_separator(line: &str, expected_cols: usize) -> Option<Vec<TableColAlign>> {
    let cells = parse_table_cells(line)?;
    if cells.len() != expected_cols {
        return None;
    }
    let mut aligns = Vec::with_capacity(cells.len());
    for cell in &cells {
        if cell.is_empty() {
            return None;
        }
        let left = cell.starts_with(':');
        let right = cell.ends_with(':');
        let inner = cell
            .strip_prefix(':')
            .unwrap_or(cell)
            .strip_suffix(':')
            .unwrap_or(cell.strip_prefix(':').unwrap_or(cell));
        if inner.is_empty() || !inner.bytes().all(|b| b == b'-') {
            return None;
        }
        let align = match (left, right) {
            (true, true) => TableColAlign::Center,
            (false, true) => TableColAlign::Right,
            _ => TableColAlign::Left,
        };
        aligns.push(align);
    }
    Some(aligns)
}

fn is_potential_table_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.len() >= 3
}

/// Parse a card's raw Markdown string into structured renderable [`MarkdownBlock`]s.
pub fn parse_card_markdown(md: &str) -> Vec<MarkdownBlock> {
    let raw_lines: Vec<&str> = md.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let mut blocks: Vec<MarkdownBlock> = Vec::new();
    let mut i = 0;

    while i < raw_lines.len() {
        let line = raw_lines[i];
        if line.trim().is_empty() {
            // Blank line breaks paragraph / heading / callout / chip merging.
            blocks.push(MarkdownBlock::Paragraph(String::new()));
            i += 1;
            continue;
        }

        // Look ahead for GFM pipe table (`header` + `| --- | --- |` separator).
        if let Some(headers) = parse_table_cells(line)
            && i + 1 < raw_lines.len()
            && let Some(alignments) = parse_table_separator(raw_lines[i + 1], headers.len())
        {
            let col_count = headers.len();
            let mut rows = Vec::new();
            i += 2;
            while i < raw_lines.len() {
                let row_line = raw_lines[i];
                if row_line.trim().is_empty() {
                    break;
                }
                let Some(mut cells) = parse_table_cells(row_line) else {
                    break;
                };
                cells.resize(col_count, String::new());
                rows.push(cells);
                i += 1;
            }
            blocks.push(MarkdownBlock::Table {
                headers,
                alignments,
                rows,
            });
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
            MarkdownLineKind::Divider => {
                blocks.push(MarkdownBlock::Divider);
            }
            MarkdownLineKind::Checklist {
                prefix_len,
                checked,
            } => {
                let text = line[prefix_len..].trim();
                blocks.push(MarkdownBlock::ChecklistItem {
                    checked,
                    text: text.to_string(),
                });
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
            MarkdownLineKind::TableRow | MarkdownLineKind::Body => {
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
        i += 1;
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
                MarkdownBlock::BulletItem(_)
                    | MarkdownBlock::OrderedItem { .. }
                    | MarkdownBlock::ChecklistItem { .. }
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
            MarkdownLineKind::Divider => {}
            MarkdownLineKind::TableRow => {
                if first_non_tag.is_none() {
                    first_non_tag = Some(line);
                }
                if first_any.is_none() {
                    first_any = Some(line);
                }
            }
            MarkdownLineKind::Bullet { prefix_len }
            | MarkdownLineKind::Ordered { prefix_len, .. }
            | MarkdownLineKind::Checklist { prefix_len, .. } => {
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

/// Result of smart Markdown `Enter` list continuation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownEnterEdit {
    pub content: String,
    /// New collapsed caret UTF-8 byte offset inside `content`.
    pub cursor: usize,
}

/// Handle `Enter` inside a Markdown card with Notion/Obsidian-style list continuation:
/// - Ordered list (`2. text`) -> inserts `\n3. ` and automatically renumbers immediately following
///   consecutive ordered items at the same indentation;
/// - Unordered list (`- text` / `* text`) -> inserts `\n- ` (or `\n* `);
/// - Checklist (`- [ ] text` / `- [x] text`) -> inserts `\n- [ ] `;
/// - Empty list item (`3. `, `- `, `- [ ] `) -> clears the empty prefix to exit the list cleanly;
/// - Non-list lines (or cursor placed inside the marker prefix) -> returns `None` for plain `\n`.
pub fn apply_markdown_smart_enter(
    content: &str,
    selection: std::ops::Range<usize>,
) -> Option<MarkdownEnterEdit> {
    let start = selection.start.min(content.len());
    let end = selection.end.min(content.len()).max(start);
    if !content.is_char_boundary(start) || !content.is_char_boundary(end) {
        return None;
    }

    let mut working = String::with_capacity(content.len() + 16);
    working.push_str(&content[..start]);
    working.push_str(&content[end..]);
    let caret = start;

    let line_start = working[..caret].rfind('\n').map_or(0, |idx| idx + 1);
    let line_end = working[caret..]
        .find('\n')
        .map_or(working.len(), |rel| caret + rel);
    let line = &working[line_start..line_end];

    let leading_spaces = line.len() - line.trim_start_matches(' ').len();
    let indent = line[..leading_spaces].to_string();

    let kind = classify_markdown_line(line);
    let prefix_len = match kind {
        MarkdownLineKind::Ordered { prefix_len, .. }
        | MarkdownLineKind::Bullet { prefix_len }
        | MarkdownLineKind::Checklist { prefix_len, .. } => prefix_len,
        _ => return None,
    };

    // Only trigger when the caret sits at or after the marker prefix.
    if caret < line_start + prefix_len {
        return None;
    }

    // Pressing Enter on an empty list item exits the list cleanly by removing the marker.
    if line[prefix_len..].trim().is_empty() {
        working.replace_range(line_start..line_end, "");
        return Some(MarkdownEnterEdit {
            content: working,
            cursor: line_start,
        });
    }

    let (insertion, renumber_from) = match kind {
        MarkdownLineKind::Ordered { number, .. } => (
            format!("\n{indent}{}. ", number + 1),
            Some((leading_spaces, number + 2)),
        ),
        MarkdownLineKind::Bullet { .. } => {
            let marker = line.as_bytes()[leading_spaces] as char;
            (format!("\n{indent}{marker} "), None)
        }
        MarkdownLineKind::Checklist { .. } => {
            let marker = line.as_bytes()[leading_spaces] as char;
            (format!("\n{indent}{marker} [ ] "), None)
        }
        _ => return None,
    };

    working.insert_str(caret, &insertion);
    let new_cursor = caret + insertion.len();

    // Auto-renumber immediately following consecutive ordered items with matching indentation.
    if let Some((target_indent, mut next_num)) = renumber_from {
        let mut scan = working[new_cursor..]
            .find('\n')
            .map_or(working.len(), |rel| new_cursor + rel + 1);

        while scan < working.len() {
            let seg_end = working[scan..]
                .find('\n')
                .map_or(working.len(), |rel| scan + rel);
            let seg = &working[scan..seg_end];
            let seg_indent = seg.len() - seg.trim_start_matches(' ').len();
            if seg_indent != target_indent {
                break;
            }
            let MarkdownLineKind::Ordered { prefix_len, .. } = classify_markdown_line(seg) else {
                break;
            };
            let new_prefix = format!("{indent}{next_num}. ");
            let old_len = prefix_len;
            let new_len = new_prefix.len();
            working.replace_range(scan..scan + old_len, &new_prefix);
            let updated_end = seg_end - old_len + new_len;
            next_num += 1;
            if updated_end >= working.len() {
                break;
            }
            scan = updated_end + 1;
        }
    }

    Some(MarkdownEnterEdit {
        content: working,
        cursor: new_cursor,
    })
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

    #[test]
    fn parses_dividers_and_checklists() {
        let md = "\
# 清单
---
- [x] 已完成
- [ ] 待完成
***";
        let blocks = parse_card_markdown(md);
        assert_eq!(
            blocks,
            vec![
                MarkdownBlock::Heading1("清单".into()),
                MarkdownBlock::Divider,
                MarkdownBlock::ChecklistItem {
                    checked: true,
                    text: "已完成".into(),
                },
                MarkdownBlock::ChecklistItem {
                    checked: false,
                    text: "待完成".into(),
                },
                MarkdownBlock::Divider,
            ]
        );
        assert_eq!(markdown_list_item_count(md), 2);
        assert_eq!(markdown_display_name("---\n- [ ] 首项"), "首项");
    }

    #[test]
    fn smart_enter_continues_renumbers_and_exits_lists() {
        // Ordered list at end -> continues with next number.
        let s1 = "1. 第一条\n2. 第二条";
        let e1 = apply_markdown_smart_enter(s1, s1.len()..s1.len()).expect("ordered enter");
        assert_eq!(e1.content, "1. 第一条\n2. 第二条\n3. ");
        assert_eq!(e1.cursor, e1.content.len());

        // Empty ordered item -> clears prefix to exit list cleanly.
        let e1_exit =
            apply_markdown_smart_enter(&e1.content, e1.cursor..e1.cursor).expect("exit list");
        assert_eq!(e1_exit.content, "1. 第一条\n2. 第二条\n");
        assert_eq!(e1_exit.cursor, e1_exit.content.len());

        // Ordered list in the middle -> inserts 3. and renumbers subsequent 3./4. to 4./5.
        let s2 = "1. A\n2. B\n3. C\n4. D\n普通段落";
        let pos_after_b = "1. A\n2. B".len();
        let e2 = apply_markdown_smart_enter(s2, pos_after_b..pos_after_b).expect("middle insert");
        assert_eq!(e2.content, "1. A\n2. B\n3. \n4. C\n5. D\n普通段落");
        assert_eq!(e2.cursor, "1. A\n2. B\n3. ".len());

        // Bullet & checklist continuation.
        let s3 = "- 第一点";
        let e3 = apply_markdown_smart_enter(s3, s3.len()..s3.len()).expect("bullet enter");
        assert_eq!(e3.content, "- 第一点\n- ");

        let s4 = "- [x] 已完成";
        let e4 = apply_markdown_smart_enter(s4, s4.len()..s4.len()).expect("checklist enter");
        assert_eq!(e4.content, "- [x] 已完成\n- [ ] ");

        // Plain body line returns None (falls back to normal newline).
        assert_eq!(apply_markdown_smart_enter("普通文本", 6..6), None);
    }

    #[test]
    fn parses_pipe_tables_with_column_alignment_and_preserves_plain_pipes() {
        let md = "\
> 对比
# 模型推理对比
| 模式 | 速度 | 准确度 |
| --- | :---: | ---: |
| 直出 | 0.4s | 72% |
| Agent | 3.8s | **96%** |

普通段落里的 A | B 不会被误判为表格";
        let blocks = parse_card_markdown(md);
        assert_eq!(
            blocks,
            vec![
                MarkdownBlock::Tag("对比".into()),
                MarkdownBlock::Heading1("模型推理对比".into()),
                MarkdownBlock::Table {
                    headers: vec!["模式".into(), "速度".into(), "准确度".into()],
                    alignments: vec![
                        TableColAlign::Left,
                        TableColAlign::Center,
                        TableColAlign::Right,
                    ],
                    rows: vec![
                        vec!["直出".into(), "0.4s".into(), "72%".into()],
                        vec!["Agent".into(), "3.8s".into(), "**96%**".into()],
                    ],
                },
                MarkdownBlock::Paragraph("普通段落里的 A | B 不会被误判为表格".into()),
            ]
        );
    }
}
