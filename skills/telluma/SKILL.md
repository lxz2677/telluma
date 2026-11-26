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
Call `list_templates` before creating your first board in a session to read the live templates (`beige`, `slate`, `editorial`), card/frame styles, node kinds, code languages, Markdown syntax, `layout_modes`, `step_arranges`, and `step_directions`.

### 2. Route to a Style Preset (Default: Generate Directly)
Choose the best-fitting style preset and **read its reference file** under `references/styles/` before authoring:

| Topic / Intent | Style Reference | Default Template |
| --- | --- | --- |
| Storytelling, teaching, product training, tutorials, concept walkthroughs | `references/styles/storytelling.md` | `beige` |
| Software architecture, code deep-dives, RFCs, benchmarks, postmortems | `references/styles/tech-arch.md` | `slate` |
| Essays, manifestos, product launches, design critiques | `references/styles/editorial-manifesto.md` | `editorial` |
| User-requested custom style (check `references/styles/` for extra `.md` files) | `references/styles/<custom>.md` | As specified |

- **Default to direct generation**: When the user does not specify a style or template, pick the best match automatically and create the board right away—do not stall with pre-generation questionnaires. In your final reply, briefly note which style and template were used so the user knows they can switch anytime (`edit_board.template` or Telluma's top-right palette button).

### 3. Choreograph 2D Spatial Layout & Shot Variety (`create_board`)
Telluma is a **2D infinite canvas**, not a rigid 1D slide strip. Pick `layout` so both **every 16:9 playback step** and the **closing full-canvas overview** feel spatial, organic, and balanced:
- `story_map` *(recommended default for most 5+ step decks)*: **2D free-roaming canvas** with collision-free relative placement. Pass optional `step_layouts` aligned with `steps` (`{ from?, dir?, arrange? }` or shorthand like `"hero_top"` / `"below_right"`):
  - `from`: earlier step index (`0`-based) or card `key` to branch off (omit to continue from the previous step or edge parent).
  - `dir`: 8 intuitive camera moves (`right`, `below`, `above`, `left`, `below_right`, `above_right`, `below_left`, `above_left`)—branch screenshots, code examples, or side callouts off the main trunk (`above_right` / `below`), and shift chapters into distinct canvas territories.
  - Even if `from`/`dir` are omitted, `story_map` auto-branches on fan-out edges and turns at chapter boundaries so long boards never collapse into a thin 1D strip.
- `chapter_map`: **Zero-config 2D serpentine chapter map**—ideal for 6–20 step courses/training decks or one-click `relayout_board`. Automatically groups `chapters` (or 3–4 steps per band) into staggered S-curved rows so the overview fills 16:9 cleanly with short non-crossing edges.
- `radial`: **360° center-outward diffusion**—best for 1 central concept with 3–6 parallel pillars.
- `flow_horizontal` / `flow_vertical`: Reserve for **short 3–5 step** linear pipelines or tight vertical layer stacks (avoid using pure 1D flows on 8+ step decks).
- `manual`: Only when explicit coordinates are requested.

**Per-step shot composition (`step_layouts[].arrange`) & anti-monotony rules** (works across all auto layouts):
- Available `arrange` recipes: `auto`, `row`, `column`, `hero_left` *(1st card hero left + side cards stacked right)*, `hero_right` *(side cards stacked left + 1st card hero right)*, `hero_top` *(1st card wide hero on top + remaining cards side-by-side below)*, `grid` *(2-col compact matrix)*.
- **Break the "left-image / right-text" rut**: Never repeat the exact same card combination and left-right order for more than **2 consecutive steps**. Actively mix shot shapes across a deck:
  1. **Solo wide hero shot**: A single `image` card (`w: 760`–`860`) with concise Markdown caption below—no companion text card needed;
  2. **Asymmetric 1+2 shots**: Alternate `hero_left` and `hero_right`, or use `hero_top` (wide screenshot/banner on top + 2 compact takeaway/tip/stat cards below);
  3. **Progressive 2-step reveal**: Show a full-screen screenshot alone in Step N, then reveal 1–2 breakdown/checklist/sticky cards in Step N+1 (using canvas flight instead of cramming every beat into one 2-column slide);
  4. **Breathing & structural beats**: Intersperse bare `plain` centered chapter headlines, compact tables/checklists, or `stat` / `bar` / `stamp` summary beats.

Choose `path` deliberately (always pass an **absolute path**):
1. User-specified path/filename if given;
2. Otherwise inside the active project workspace (`<workspace_root>/<topic-name>.telluma`);
3. Global fallback: `~/Documents/<topic-name>.telluma`.

Authoring basics:
- Wire `edges`, `frees` (`wrap_nodes`, `above_node`, `below_node`, `around_node`), `lock_groups`, `steps`, and `step_layouts` via short semantic `key` identifiers; omit `x`/`y` outside `manual` layout so Telluma measures real CoreText heights and image aspect ratios with zero overlap (wide screenshots auto-default to `540`–`600px`).
- Place 2–4 complementary cards in the same `steps` sub-array to reveal them together, and repeat an earlier key in a later step for a **revisit focus** (glides back without re-hiding—and in `story_map`, the next step naturally branches right off that revisited anchor!).
- Use `step_names` for clear Play Order labels, `step_notes` when spoken presenter cues are helpful, and `chapters` + `show_progress: true` for longer 5+ step decks.

### 4. Visual Self-Check, Delivery & Export
- **Visual preview (`render_preview`)**: After creating or substantially editing a board, call `render_preview` (`mode: "overview"` and/or `mode: "step"` on key steps) to inspect the real rendered PNG. Check **both micro-legibility and macro-composition**:
  - Micro: awkward text wrapping, cramped cards, or crowded edges;
  - Macro: **is the overview a balanced 2D map** (not a skinny noodle/flagpole), and **do 3+ consecutive steps repeat the same silhouette** (e.g., identical left-image/right-text blocks)? If so, vary `step_layouts` (`arrange` / `dir`), adjust card widths, or split/merge steps via `edit_board` or `relayout_board` before delivering.
  - Pass `output_path` (and optional `width` up to `2560`, `theme_mode: "light" | "dark"`) whenever the user also wants a crisp standalone PNG image for docs, articles, or websites.
- **Live desktop preview (`open_in_telluma`)**: Call `open_in_telluma` when the user wants to view, rehearse, or tweak in Telluma. If the file is already open, Telluma hot-reloads it in place as one `⌘Z`-undoable step—prefer editing the same `.telluma` path over creating `v2`/`v3` duplicates.
- **Standalone offline HTML (`export_html`)**: Export a self-contained single-file deck for any browser/tablet/phone (`theme_mode: "auto" | "light" | "dark"`, `include_notes: false` by default for privacy or `true` for `#presenter` dual-screen notes).

---

## Finding & Editing an Existing Board
- When the user mentions an existing board without a full path, call `list_recent_boards` first (with optional `query`).
- Call `inspect_board` before editing—it returns each node's real measured height `h` alongside `x`/`y`/`w`; pass `include_full_content: true` whenever modifying exact copy, code, links, frames, or edge sides.
- Apply incremental edits via `edit_board` (supports `template` hot-switching, node/edge/free CRUD, `image_path` swaps, `lock_groups`/`unlock_items`, `set_steps` with revisits, `set_step_names`, `set_step_notes`, `set_chapters`, `show_progress`, and optional `relayout` + `step_layouts`).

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
