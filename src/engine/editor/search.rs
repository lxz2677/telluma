//! Pure-logic edit-mode canvas search across cards, code blocks, free elements, and edge labels.

use super::*;

/// Canvas element matched by edit-mode search (`⌘F`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchTarget {
    Node(NodeId),
    Free(FreeId),
    Edge(EdgeId),
}

/// One ranked search hit on the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    pub target: SearchTarget,
}

fn matches_all_tokens(haystacks: &[&str], tokens: &[String]) -> bool {
    tokens.iter().all(|tok| {
        haystacks
            .iter()
            .any(|text| !text.is_empty() && text.to_lowercase().contains(tok.as_str()))
    })
}

/// Search all editable text on `board` (case-insensitive; whitespace-separated tokens must all match).
///
/// Matches are returned in presentation-friendly order:
/// 1. Cards (`Text`, `Sticky`, `Image` caption, `Code` title/file/code/lang) ordered by playback step;
/// 2. Free elements (`Frame` title, `Label` text);
/// 3. Edges with non-empty labels.
pub fn search_board(board: &Board, query: &str) -> Vec<SearchMatch> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }

    let mut ranked_nodes: Vec<(usize, usize, NodeId)> = Vec::new();
    for (idx, node) in board.nodes.iter().enumerate() {
        let hit = match &node.content {
            NodeContent::Text { markdown, .. }
            | NodeContent::Sticky { markdown }
            | NodeContent::Image { markdown, .. }
            | NodeContent::Video { markdown, .. } => matches_all_tokens(&[markdown.as_str()], &tokens),
            NodeContent::Code {
                lang,
                code,
                title,
                file,
                ..
            } => matches_all_tokens(
                &[
                    title.as_str(),
                    file.as_str(),
                    code.as_str(),
                    lang.display_name(),
                ],
                &tokens,
            ),
            NodeContent::Stat { label, value, note } => {
                matches_all_tokens(&[label.as_str(), value.as_str(), note.as_str()], &tokens)
            }
            NodeContent::Bar { title, items } => {
                let mut haystacks: Vec<&str> = Vec::with_capacity(1 + items.len() * 2);
                haystacks.push(title.as_str());
                for item in items {
                    haystacks.push(item.label.as_str());
                    haystacks.push(item.display.as_str());
                }
                matches_all_tokens(&haystacks, &tokens)
            }
            NodeContent::Stamp { text } => matches_all_tokens(&[text.as_str()], &tokens),
        };
        if hit {
            let rank = board.rank(node.id).unwrap_or(usize::MAX);
            ranked_nodes.push((rank, idx, node.id));
        }
    }
    ranked_nodes.sort_by_key(|&(rank, idx, _)| (rank, idx));

    let mut out: Vec<SearchMatch> = ranked_nodes
        .into_iter()
        .map(|(_, _, id)| SearchMatch {
            target: SearchTarget::Node(id),
        })
        .collect();

    for free in &board.frees {
        let text = match &free.content {
            FreeContent::Frame { title, .. } => title.as_str(),
            FreeContent::Label { text } => text.as_str(),
            FreeContent::Shape { .. } => "",
        };
        if !text.is_empty() && matches_all_tokens(&[text], &tokens) {
            out.push(SearchMatch {
                target: SearchTarget::Free(free.id),
            });
        }
    }

    for edge in &board.edges {
        if !edge.label.is_empty() && matches_all_tokens(&[edge.label.as_str()], &tokens) {
            out.push(SearchMatch {
                target: SearchTarget::Edge(edge.id),
            });
        }
    }

    out
}
