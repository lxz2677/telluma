---
name: telluma
description: >-
  Use this skill when the user asks to create, design, edit, relayout, preview,
  or export a Telluma infinite-canvas presentation (`.telluma` board, PNG preview,
  or offline playable HTML deck) via the Telluma MCP server—such as turning an
  outline, article, codebase, architecture, or teaching topic into an animated
  step-by-step visual story.
---

# Telluma Board Authoring Guide (MCP + Skill)

Telluma is an infinite-canvas presentation tool built for walkthroughs, teaching, and live talks: cards are arranged spatially on a canvas, connected by smooth Bézier arrows, and revealed smoothly in playback `steps` with animated camera flights.

Use the **Telluma MCP tools** to produce clean, structured `.telluma` boards. Never hand-craft `.telluma` ZIP archives or internal `document.json` files directly.

> **Content Language**: Write all card titles, body text, edge labels, frame titles, and speaker notes in the **same language the user is speaking** (Chinese if the user writes in Chinese, English if in English).

---

## Standard Workflow

### 1. Discover Live Capabilities (`list_templates`)
Call `list_templates` before creating your first board in a session to read the live templates (`beige`, `slate`, `editorial`), card/frame styles, node kinds, code languages, Markdown syntax, and `layout_modes`.

### 2. Route to a Style Preset (Default: Generate Directly)
Choose the best-fitting style preset and **read its reference file** under `references/styles/` before authoring:

| Topic / Intent | Style Reference | Default Template |
| --- | --- | --- |
| Storytelling, teaching, tutorials, concept walkthroughs | `references/styles/storytelling.md` | `beige` |
| Software architecture, code deep-dives, RFCs, benchmarks, postmortems | `references/styles/tech-arch.md` | `slate` |
| Essays, manifestos, product launches, design critiques | `references/styles/editorial-manifesto.md` | `editorial` |
| User-requested custom style (check `references/styles/` for extra `.md` files) | `references/styles/<custom>.md` | As specified |

- **Default to direct generation**: When the user does not specify a style or template, pick the best match automatically and create the board right away—do not stall with pre-generation questionnaires. In your final reply, briefly note which style and template were used so the user knows they can switch anytime (`edit_board.template` or Telluma's top-right palette button).

### 3. Plan Layout & Create the Board (`create_board`)
Pick `layout` for Telluma's **16:9 widescreen** playback viewport:
- `flow_vertical`: Top-to-bottom flow with multi-card steps arranged **side-by-side horizontally**—recommended whenever steps reveal 2–3 sibling cards together or show layered architectures.
- `flow_horizontal` *(default)*: Left-to-right flow—best for timelines, pipelines, and causal chains made mostly of single-card steps.
- `radial`: **360° center-outward diffusion**—Step 0 at center, subsequent steps radiating clockwise with collision avoidance. Ideal for one core concept with N pillars.
- `manual`: Only when explicit coordinates are requested.

Choose `path` deliberately (always pass an **absolute path**):
1. User-specified path/filename if given;
2. Otherwise inside the active project workspace (`<workspace_root>/<topic-name>.telluma`);
3. Global fallback: `~/Documents/<topic-name>.telluma`.

Authoring basics:
- Wire `edges`, `frees` (`wrap_nodes`, `above_node`, `below_node`, `around_node`), `lock_groups`, and `steps` via short semantic `key` identifiers; omit `x`/`y` outside `manual` layout so Telluma measures real CoreText heights with zero overlap.
- Place 2–3 parallel cards in the same `steps` sub-array to reveal them together, and repeat an earlier key in a later step for a **revisit focus** (glides back without re-hiding).
- Use `step_names` for clear Play Order labels, `step_notes` when spoken presenter cues are helpful, and `chapters` + `show_progress: true` for longer 5+ step decks.

### 4. Visual Self-Check, Delivery & Export
- **Visual preview (`render_preview`)**: After creating or substantially editing a board, call `render_preview` (`mode: "overview"` and/or `mode: "step"` on key steps) to inspect the real rendered PNG. If text wraps awkwardly, a step feels cramped, or edges look crowded, refine with `edit_board` before delivering. Pass `output_path` (and optional `width` up to `2560`, `theme_mode: "light" | "dark"`) whenever the user also wants a crisp standalone PNG image for docs, articles, or websites.
- **Live desktop preview (`open_in_telluma`)**: Call `open_in_telluma` when the user wants to view, rehearse, or tweak in Telluma. If the file is already open, Telluma hot-reloads it in place as one `⌘Z`-undoable step—prefer editing the same `.telluma` path over creating `v2`/`v3` duplicates.
- **Standalone offline HTML (`export_html`)**: Export a self-contained single-file deck for any browser/tablet/phone (`theme_mode: "auto" | "light" | "dark"`, `include_notes: false` by default for privacy or `true` for `#presenter` dual-screen notes).

---

## Finding & Editing an Existing Board
- When the user mentions an existing board without a full path, call `list_recent_boards` first (with optional `query`).
- Call `inspect_board` before editing—pass `include_full_content: true` whenever modifying exact copy, code, links, frames, or edge sides.
- Apply incremental edits via `edit_board` (supports `template` hot-switching, node/edge/free CRUD, `image_path` swaps, `lock_groups`/`unlock_items`, `set_steps` with revisits, `set_step_names`, `set_step_notes`, `set_chapters`, `show_progress`, and optional `relayout`).

---

## Card Toolkit Reference
- **`text`**:
  - `size`: `"s"` / `"m"` / `"l"`; `align`: `"left"` / `"center"`; `rotation`: optional gentle tilt (e.g. `-2.5` / `2.5`).
  - `surface`: `"solid"` *(filled card)*, `"outline"` *(wireframe)*, `"plain"` *(frameless bare text, no play-mode box ring)*, `"callout"` *(tinted strip with left accent bar)*.
  - Markdown: `> eyebrow`, `#`/`##`/`###` headings, `---` divider, pipe tables (`| A | B |` + `| --- | ---: |`), 2-level lists (`- ` / `1. ` / `- [ ]`), `**bold**`, `*italic*`, `~~strike~~`, `==highlight==`, `` `code` ``, `[label](https://...)` links, and bare `https://...` URLs (rendered as compact clickable pills).
- **`sticky`**: Tilted note (`-1.8°`) for questions, quotes, or side callouts.
- **`code`**: Syntax-highlighted block (`python`, `typescript`, `javascript`, `rust`, `shell`, `json`) with `title`, `file`, and `line_numbers`.
- **`image`**: Local `image_path` auto-embedded into `.telluma`, optional caption Markdown, and `frame`: `"none"` / `"window"` / `"polaroid"`.
- **Atomic mini-cards**:
  - `stat`: `label` + hero `value` (e.g. `"120 FPS"`, `"99.8%"`) + optional `note`.
  - `bar`: `title` + `items: [{ label, value, display? }]` (2–6 auto-normalized horizontal bars).
  - `stamp`: Short tilted verdict badge (`text`, `-4°`, default `accent` style).
- **Color slots (`card_styles` & `frame_styles`)**: All 3 templates (`beige`, `slate`, `editorial`) share the exact same 9 card slots (`default`, `soft`, `dark`, `accent`, `sticky`, `sage`, `sky`, `rose`, `lavender`) and 5 frame slots (`default`, `sage`, `sky`, `rose`, `lavender`) with identical typography metrics—limit `accent` to 1–2 focal cards per board so hierarchy stays clear.
