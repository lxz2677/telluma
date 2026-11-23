//! Minimal Markdown parser for `Text` cards (`> tag`, `# H1`, `## H2`, `### H3`, 2-level
//! `- ` / `1. ` / `- [ ] ` lists, `| table |`, and plain paragraphs), shared across model queries,
//! Retina card rendering, HTML export, layout measurement, and live editing.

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
    /// `### text` — tertiary subheading (consecutive `### ` lines merge with `\n`).
    Heading3(String),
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
    /// `- text` or `* text` — unordered bullet item (`indent`: `0` = level 1, `1` = level 2).
    BulletItem { indent: u8, text: String },
    /// `1. text` — ordered numbered item (`indent`: `0` = level 1, `1` = level 2).
    OrderedItem {
        indent: u8,
        number: usize,
        text: String,
    },
    /// `- [ ] text` or `- [x] text` — task checklist item (`indent`: `0` = level 1, `1` = level 2).
    ChecklistItem {
        indent: u8,
        checked: bool,
        text: String,
    },
}

/// Live-editing classification for a single raw Markdown line, including the UTF-8 byte length
/// of its syntax prefix (so the live editor can dim `# ` / `> ` or tint `1. ` / `- `).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownLineKind {
    Tag { prefix_len: usize },
    Heading1 { prefix_len: usize },
    Heading2 { prefix_len: usize },
    Heading3 { prefix_len: usize },
    Divider,
    TableRow,
    Bullet { prefix_len: usize, indent: u8 },
    Ordered {
        prefix_len: usize,
        number: usize,
        indent: u8,
    },
    Checklist {
        prefix_len: usize,
        checked: bool,
        indent: u8,
    },
    Body,
}

/// Classify a single raw line of card Markdown without allocating.
pub fn classify_markdown_line(line: &str) -> MarkdownLineKind {
    let trimmed_start = line.trim_start_matches([' ', '\t']);
    let leading = line.len() - trimmed_start.len();
    let indent_cols: usize = line[..leading]
        .bytes()
        .map(|b| if b == b'\t' { 2 } else { 1 })
        .sum();
    let list_indent: u8 = if indent_cols >= 2 { 1 } else { 0 };

    if trimmed_start.starts_with("### ") {
        return MarkdownLineKind::Heading3 {
            prefix_len: leading + 4,
        };
    }
    if trimmed_start.starts_with("## ") {
        return MarkdownLineKind::Heading2 {
            prefix_len: leading + 3,
        };
    }
    if trimmed_start.starts_with("# ") {
        return MarkdownLineKind::Heading1 {
            prefix_len: leading + 2,
        };
    }
    if trimmed_start.starts_with("> ") {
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
            indent: list_indent,
        };
    }
    if trimmed_start.starts_with("- ") || trimmed_start.starts_with("* ") {
        return MarkdownLineKind::Bullet {
            prefix_len: leading + 2,
            indent: list_indent,
        };
    }
    if let Some((num, prefix_bytes)) = parse_ordered_prefix(trimmed_start) {
        return MarkdownLineKind::Ordered {
            prefix_len: leading + prefix_bytes,
            number: num,
            indent: list_indent,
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
            MarkdownLineKind::Heading3 { prefix_len } => {
                let text = line[prefix_len..].trim();
                if !text.is_empty() {
                    if let Some(MarkdownBlock::Heading3(prev)) = blocks.last_mut() {
                        prev.push('\n');
                        prev.push_str(text);
                    } else {
                        blocks.push(MarkdownBlock::Heading3(text.to_string()));
                    }
                }
            }
            MarkdownLineKind::Divider => {
                blocks.push(MarkdownBlock::Divider);
            }
            MarkdownLineKind::Checklist {
                prefix_len,
                checked,
                indent,
            } => {
                let text = line[prefix_len..].trim();
                blocks.push(MarkdownBlock::ChecklistItem {
                    indent,
                    checked,
                    text: text.to_string(),
                });
            }
            MarkdownLineKind::Bullet { prefix_len, indent } => {
                let text = line[prefix_len..].trim();
                blocks.push(MarkdownBlock::BulletItem {
                    indent,
                    text: text.to_string(),
                });
            }
            MarkdownLineKind::Ordered {
                prefix_len,
                number,
                indent,
            } => {
                let text = line[prefix_len..].trim();
                blocks.push(MarkdownBlock::OrderedItem {
                    indent,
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
                MarkdownBlock::BulletItem { .. }
                    | MarkdownBlock::OrderedItem { .. }
                    | MarkdownBlock::ChecklistItem { .. }
            )
        })
        .count()
}

/// Extract a clean display name for the playback-order panel from a Markdown card.
///
/// Prefers the first `# ` heading, then `## `, then `### `, then the first non-tag line, then any non-empty line.
pub fn markdown_display_name(md: &str) -> String {
    let mut first_h2: Option<&str> = None;
    let mut first_h3: Option<&str> = None;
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
            MarkdownLineKind::Heading3 { prefix_len } => {
                let t = line[prefix_len..].trim();
                if !t.is_empty() && first_h3.is_none() {
                    first_h3 = Some(t);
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
            MarkdownLineKind::Bullet { prefix_len, .. }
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
        .or(first_h3)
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

    let leading_bytes = line.len() - line.trim_start_matches([' ', '\t']).len();
    let indent = line[..leading_bytes].to_string();

    let kind = classify_markdown_line(line);
    let (prefix_len, list_indent) = match kind {
        MarkdownLineKind::Ordered {
            prefix_len, indent, ..
        }
        | MarkdownLineKind::Bullet { prefix_len, indent }
        | MarkdownLineKind::Checklist {
            prefix_len, indent, ..
        } => (prefix_len, indent),
        _ => return None,
    };

    // Only trigger when the caret sits at or after the marker prefix.
    if caret < line_start + prefix_len {
        return None;
    }

    // Pressing Enter on an empty level-2 list item outdents it back to level 1 (and renumbers
    // ordered items cleanly); pressing Enter on an empty level-1 list item exits the list cleanly.
    if line[prefix_len..].trim().is_empty() {
        if list_indent > 0 && leading_bytes > 0 {
            let unindented = line[leading_bytes..].to_string();
            let mut new_cursor = line_start + unindented.len();
            working.replace_range(line_start..line_end, &unindented);
            normalize_ordered_list_block(&mut working, &mut new_cursor, line_start, false);
            return Some(MarkdownEnterEdit {
                content: working,
                cursor: new_cursor,
            });
        }
        working.replace_range(line_start..line_end, "");
        return Some(MarkdownEnterEdit {
            content: working,
            cursor: line_start,
        });
    }

    let (insertion, is_ordered) = match kind {
        MarkdownLineKind::Ordered { number, .. } => (format!("\n{indent}{}. ", number + 1), true),
        MarkdownLineKind::Bullet { .. } => {
            let marker = line.as_bytes()[leading_bytes] as char;
            (format!("\n{indent}{marker} "), false)
        }
        MarkdownLineKind::Checklist { .. } => {
            let marker = line.as_bytes()[leading_bytes] as char;
            (format!("\n{indent}{marker} [ ] "), false)
        }
        _ => return None,
    };

    working.insert_str(caret, &insertion);
    let mut new_cursor = caret + insertion.len();

    // Auto-renumber ordered items in the surrounding list block (spanning across mixed sublists).
    if is_ordered {
        let new_line_start = caret + 1;
        normalize_ordered_list_block(&mut working, &mut new_cursor, new_line_start, true);
    }

    Some(MarkdownEnterEdit {
        content: working,
        cursor: new_cursor,
    })
}

/// Handle `Tab` (indent to level 2) and `Shift+Tab` (outdent to level 1) on a Markdown list line.
///
/// Automatically renumbers surrounding ordered list items (including mixed ordered/unordered
/// two-level lists) and keeps the cursor aligned.
/// Returns `None` if the current line is not a list item or already at the target indent limit.
pub fn apply_markdown_list_indent(
    content: &str,
    selection: std::ops::Range<usize>,
    outdent: bool,
) -> Option<MarkdownEnterEdit> {
    let caret = selection.start.min(content.len());
    if !content.is_char_boundary(caret) {
        return None;
    }
    let line_start = content[..caret].rfind('\n').map_or(0, |idx| idx + 1);
    let line_end = content[caret..]
        .find('\n')
        .map_or(content.len(), |rel| caret + rel);
    let line = &content[line_start..line_end];

    let list_indent = match classify_markdown_line(line) {
        MarkdownLineKind::Bullet { indent, .. }
        | MarkdownLineKind::Ordered { indent, .. }
        | MarkdownLineKind::Checklist { indent, .. } => indent,
        _ => return None,
    };

    let leading_bytes = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut working = content.to_string();
    let mut new_cursor;
    if outdent {
        if leading_bytes == 0 {
            return None;
        }
        working.replace_range(line_start..line_start + leading_bytes, "");
        new_cursor = if caret >= line_start + leading_bytes {
            caret - leading_bytes
        } else {
            line_start
        };
    } else {
        // Cap cleanly at 2 list levels (`indent` 0 -> 1).
        if list_indent >= 1 {
            return None;
        }
        working.replace_range(line_start..line_start + leading_bytes, "  ");
        new_cursor = if caret >= line_start + leading_bytes {
            caret + 2 - leading_bytes
        } else {
            line_start + 2
        };
    }

    normalize_ordered_list_block(&mut working, &mut new_cursor, line_start, false);
    Some(MarkdownEnterEdit {
        content: working,
        cursor: new_cursor,
    })
}

/// Renumber all ordered items in the contiguous Markdown list block containing `anchor_line_start`.
///
/// - Level-1 (`indent == 0`) ordered runs step sequentially across any nested level-2 sublists
///   (whether the sublists are ordered, unordered, or checklists).
/// - Level-2 (`indent == 1`) ordered runs always restart at `1.` under each parent or after any
///   non-ordered level-2 item.
/// - Adjusts `cursor` cleanly whenever a marker's byte length changes (e.g. `10.` -> `1.`).
fn normalize_ordered_list_block(
    working: &mut String,
    cursor: &mut usize,
    anchor_line_start: usize,
    preserve_first_l1_start: bool,
) {
    let is_list_line = |seg: &str| {
        matches!(
            classify_markdown_line(seg),
            MarkdownLineKind::Bullet { .. }
                | MarkdownLineKind::Ordered { .. }
                | MarkdownLineKind::Checklist { .. }
        )
    };

    // Walk backward from `anchor_line_start` to find the first line of the contiguous list block.
    let mut block_start = anchor_line_start.min(working.len());
    while block_start > 0 {
        let prev_end = block_start - 1;
        let prev_start = working[..prev_end].rfind('\n').map_or(0, |i| i + 1);
        if is_list_line(&working[prev_start..prev_end]) {
            block_start = prev_start;
        } else {
            break;
        }
    }

    let mut l1_num = 0usize;
    let mut l2_num = 0usize;
    let mut is_first_line = true;
    let mut scan = block_start;

    while scan <= working.len() {
        let seg_end = working[scan..]
            .find('\n')
            .map_or(working.len(), |rel| scan + rel);
        let seg = &working[scan..seg_end];
        let kind = classify_markdown_line(seg);

        let replacement: Option<(usize, String)> = match kind {
            MarkdownLineKind::Ordered {
                prefix_len,
                number,
                indent,
            } => {
                let desired = if indent == 0 {
                    l2_num = 0;
                    if l1_num == 0 {
                        l1_num = if is_first_line && preserve_first_l1_start && number > 0 {
                            number
                        } else {
                            1
                        };
                    } else {
                        l1_num += 1;
                    }
                    l1_num
                } else {
                    l2_num += 1;
                    l2_num
                };

                if desired != number {
                    let leading_bytes = seg.len() - seg.trim_start_matches([' ', '\t']).len();
                    let lead = &seg[..leading_bytes];
                    Some((prefix_len, format!("{lead}{desired}. ")))
                } else {
                    None
                }
            }
            MarkdownLineKind::Bullet { indent, .. }
            | MarkdownLineKind::Checklist { indent, .. } => {
                if indent == 0 {
                    l1_num = 0;
                    l2_num = 0;
                } else {
                    // A level-2 non-ordered item ends any level-2 ordered run while preserving
                    // the enclosing level-1 ordered sequence!
                    l2_num = 0;
                }
                None
            }
            _ => break,
        };

        let updated_end = if let Some((old_len, new_prefix)) = replacement {
            let new_len = new_prefix.len();
            working.replace_range(scan..scan + old_len, &new_prefix);
            let old_prefix_end = scan + old_len;
            if *cursor >= old_prefix_end {
                *cursor = (*cursor as isize + new_len as isize - old_len as isize) as usize;
            } else if *cursor > scan {
                *cursor = (*cursor).min(scan + new_len);
            }
            (seg_end as isize + new_len as isize - old_len as isize) as usize
        } else {
            seg_end
        };

        is_first_line = false;
        if updated_end >= working.len() {
            break;
        }
        scan = updated_end + 1;
    }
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
                    indent: 0,
                    number: 1,
                    text: "搜索网页".into(),
                },
                MarkdownBlock::OrderedItem {
                    indent: 0,
                    number: 2,
                    text: "读写文件".into(),
                },
                MarkdownBlock::BulletItem {
                    indent: 0,
                    text: "补充条目".into(),
                },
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
                    indent: 0,
                    checked: true,
                    text: "已完成".into(),
                },
                MarkdownBlock::ChecklistItem {
                    indent: 0,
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
    fn parses_heading3_and_two_level_nested_lists() {
        let md = "\
# 一级标题
## 二级标题
### 三级标题A
### 三级标题B
- 一级无序
  - 二级无序
\t* Tab缩进二级
1. 一级有序
  1. 二级有序
- [ ] 一级待办
  - [x] 二级已完成";
        let blocks = parse_card_markdown(md);
        assert_eq!(
            blocks,
            vec![
                MarkdownBlock::Heading1("一级标题".into()),
                MarkdownBlock::Heading2("二级标题".into()),
                MarkdownBlock::Heading3("三级标题A\n三级标题B".into()),
                MarkdownBlock::BulletItem {
                    indent: 0,
                    text: "一级无序".into(),
                },
                MarkdownBlock::BulletItem {
                    indent: 1,
                    text: "二级无序".into(),
                },
                MarkdownBlock::BulletItem {
                    indent: 1,
                    text: "Tab缩进二级".into(),
                },
                MarkdownBlock::OrderedItem {
                    indent: 0,
                    number: 1,
                    text: "一级有序".into(),
                },
                MarkdownBlock::OrderedItem {
                    indent: 1,
                    number: 1,
                    text: "二级有序".into(),
                },
                MarkdownBlock::ChecklistItem {
                    indent: 0,
                    checked: false,
                    text: "一级待办".into(),
                },
                MarkdownBlock::ChecklistItem {
                    indent: 1,
                    checked: true,
                    text: "二级已完成".into(),
                },
            ]
        );
        assert_eq!(markdown_list_item_count(md), 7);
        assert_eq!(markdown_display_name("### 仅三级标题\n正文"), "仅三级标题");
        assert_eq!(
            markdown_display_name("## 二级优先\n### 三级次之"),
            "二级优先"
        );
    }

    #[test]
    fn smart_enter_and_tab_handle_two_level_lists() {
        // Tab indents level 1 -> level 2 and caps at level 2.
        let s = "- 主项\n- 子项";
        let e_in = apply_markdown_list_indent(s, s.len()..s.len(), false).expect("indent");
        assert_eq!(e_in.content, "- 主项\n  - 子项");
        assert_eq!(e_in.cursor, e_in.content.len());
        assert_eq!(
            apply_markdown_list_indent(&e_in.content, e_in.cursor..e_in.cursor, false),
            None
        );

        // Enter on non-empty level-2 item keeps indentation.
        let e_cont =
            apply_markdown_smart_enter(&e_in.content, e_in.cursor..e_in.cursor).expect("sub enter");
        assert_eq!(e_cont.content, "- 主项\n  - 子项\n  - ");
        assert_eq!(e_cont.cursor, e_cont.content.len());

        // Enter on empty level-2 item outdents to level 1; next Enter exits list.
        let e_out = apply_markdown_smart_enter(&e_cont.content, e_cont.cursor..e_cont.cursor)
            .expect("outdent on empty sub");
        assert_eq!(e_out.content, "- 主项\n  - 子项\n- ");
        assert_eq!(e_out.cursor, e_out.content.len());
        let e_exit = apply_markdown_smart_enter(&e_out.content, e_out.cursor..e_out.cursor)
            .expect("exit on empty level 1");
        assert_eq!(e_exit.content, "- 主项\n  - 子项\n");

        // Shift+Tab outdents level 2 -> level 1, and returns None on level 1.
        let e_shift =
            apply_markdown_list_indent(&e_in.content, e_in.cursor..e_in.cursor, true).expect("shift-tab");
        assert_eq!(e_shift.content, "- 主项\n- 子项");
        assert_eq!(e_shift.cursor, e_shift.content.len());
        assert_eq!(
            apply_markdown_list_indent(&e_shift.content, e_shift.cursor..e_shift.cursor, true),
            None
        );

        // Ordered list Tab resets level-2 numbering to `1.`, and renumbers subsequent L1 items.
        let ord = "1. 第一条\n2. 第二条\n3. ";
        let ord_tab = apply_markdown_list_indent(ord, ord.len()..ord.len(), false).expect("ord tab");
        assert_eq!(ord_tab.content, "1. 第一条\n2. 第二条\n  1. ");
        assert_eq!(ord_tab.cursor, ord_tab.content.len());

        // Indenting middle item `2. B` turns it into `  1. B` and shifts `3. C` -> `2. C`.
        let ord_mid = "1. A\n2. B\n3. C";
        let b_end = "1. A\n2. B".len();
        let mid_tab = apply_markdown_list_indent(ord_mid, b_end..b_end, false).expect("mid tab");
        assert_eq!(mid_tab.content, "1. A\n  1. B\n2. C");
        assert_eq!(mid_tab.cursor, "1. A\n  1. B".len());

        // Outdenting empty level-2 ordered item via Enter resumes parent level-1 sequence (`2.` -> `3.`).
        let sub_empty = "1. A\n2. B\n  1. B1\n  2. ";
        let sub_out = apply_markdown_smart_enter(sub_empty, sub_empty.len()..sub_empty.len())
            .expect("empty sub ordered enter");
        assert_eq!(sub_out.content, "1. A\n2. B\n  1. B1\n3. ");
        assert_eq!(sub_out.cursor, sub_out.content.len());

        // Mixed list (L1 ordered + L2 bullets + L1 ordered): inserting after `1.` renumbers across L2 bullets!
        let mixed = "1. A\n2. B\n  - 子点\n3. C";
        let a_end = "1. A".len();
        let mixed_enter = apply_markdown_smart_enter(mixed, a_end..a_end).expect("mixed enter");
        assert_eq!(mixed_enter.content, "1. A\n2. \n3. B\n  - 子点\n4. C");
        assert_eq!(mixed_enter.cursor, "1. A\n2. ".len());

        // L1 unordered + L2 ordered: Shift+Tab on L2 ordered restarts L1 at `1.` after bullet.
        let u_then_o = "- 准备\n  1. 护照\n  2. 账单";
        let o2_end = u_then_o.len();
        let uo_out = apply_markdown_list_indent(u_then_o, o2_end..o2_end, true).expect("uo outdent");
        assert_eq!(uo_out.content, "- 准备\n  1. 护照\n1. 账单");
        assert_eq!(uo_out.cursor, uo_out.content.len());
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
