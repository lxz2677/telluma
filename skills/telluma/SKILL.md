---
name: telluma
description: >-
  Use this skill when the user asks to create, design, edit, relayout, or export
  a Telluma infinite-canvas presentation (`.telluma` board or offline playable HTML
  deck) via the Telluma MCP server—such as turning an outline, article, codebase,
  architecture, or teaching topic into an animated step-by-step visual story.
---

# Telluma Board Authoring Guide (MCP + Skill)

Telluma is an infinite-canvas presentation tool built for walkthroughs, teaching, and live talks: cards are arranged spatially on a canvas, connected by smooth Bézier arrows, and revealed smoothly in playback `steps` with animated camera flights.

Your job is to use the **Telluma MCP tools** to produce **clear, natural, visually restrained** standard `.telluma` boards. Never hand-craft `.telluma` ZIP archives or internal `document.json` files directly.

> **Content Language**: Write all card titles, body text, edge labels, and frame titles in the **same language the user is speaking** (e.g., Chinese if the user writes in Chinese, English if in English).

---

## Standard 4-Step Workflow

### 1. Discover Live Capabilities First (`list_templates`)
Always call `list_templates` before creating your first board in a session. Read the live template definitions, card styles (`card_styles`), frame styles (`frame_styles`), node kinds, supported code languages, Markdown syntax, and `layout_modes` from the response instead of guessing style IDs from memory.

### 2. Plan the Narrative Shape, Layout, and Pacing
- **Match the topic's natural shape—don't force a rigid 5-step template**:
  - A debugging story can open on the real symptom and trace backward to root cause.
  - A trade-off or architecture decision can jump straight into a crisp 2-column contrast.
  - A codebase or system walkthrough can anchor on a central architecture card, dive into modules, and **revisit** the overview to tie everything together.
- Choose `layout` intentionally to match both the content shape and Telluma's **16:9 widescreen** playback viewport:
  - `flow_vertical`: Top-to-bottom progression where cards inside a multi-card step sit **side-by-side horizontally**—strongly recommended whenever the deck has multi-card comparison/branch/parallel-module steps (2–3 cards revealed together), layered architectures, or top-down decompositions, because side-by-side cards fill 16:9 much larger and keep arrows clean.
  - `flow_horizontal` *(default)*: Left-to-right progression—best for workflows, timelines, and causal chains made mostly of single-card steps (or very compact 2-card steps). Avoid stacking tall multi-bullet cards vertically in one step under `flow_horizontal`; split them into sequential steps or switch to `flow_vertical`.
  - `radial`: **360° center-outward diffusion**—Step 0 sits dead-center at `(0, 0)` and subsequent steps radiate clockwise with automatic collision avoidance. Best for "one core concept with N pillars / perspectives / feature overview".
  - `manual`: Only when the user explicitly requests exact coordinates or fine-grained manual positioning.

### 3. Choose the Save Path Deliberately (`create_board`)
You control the exact output file location via the `path` parameter (parent directories and the `.telluma` extension are created automatically). Follow this priority order and **always pass an absolute path** so saving never depends on the MCP server process's working directory:
1. **User-specified path**: If the user names a folder or filename, save there exactly.
2. **Active project / workspace directory**: When working inside a project workspace, default to saving inside that project—for example `<workspace_root>/<descriptive-topic-name>.telluma`, or inside an existing boards/slides/docs subfolder if the project already organizes presentations there.
3. **Global fallback**: Only when there is no active project workspace, default to `~/Documents/<descriptive-topic-name>.telluma`.

When calling `create_board`:
- Assign short semantic `key` identifiers (e.g., `"intro"`, `"loop"`, `"tradeoff"`) to wire `edges`, `frees`, `lock_groups`, and `steps`.
- Omit `x` and `y` unless using `manual` layout—Telluma measures real CoreText heights on macOS and guarantees zero card overlap.
- Use `wrap_nodes: ["key1", "key2"]` on `frame` elements so Telluma wraps the group tightly, and optionally set `style` (`default`, `sage`, `sky`, `rose`, `lavender`) to separate major zones calmly.
- Use `above_node` / `below_node` on `label` elements and `around_node` on `ellipse` elements for automatic anchoring.
- Optionally give a `free` element a `key` and pass `lock_groups: [["zone_key", "card_a", "card_b"]]` when you want a frame or annotation locked to its cards so the user drags them as one unit.

### 4. Deliver, Live-Iterate, or Export
- **Live hot-reload (`open_in_telluma`)**: Call `open_in_telluma` after creating or updating a board when the user wants to view, tweak, or rehearse in desktop Telluma. If that `.telluma` file is **already open** in Telluma, the app automatically hot-reloads the updated board in place (as a single `⌘Z`-undoable step)—so prefer editing the same `.telluma` path in place rather than spawning `v2`/`v3` duplicates.
- **Standalone HTML (`export_html`)**: If the user wants a shareable single-file deck for any browser/tablet/phone, call `export_html` (saved next to the `.telluma` file unless `output_path` is given). Optionally pass `theme_mode` (`"auto"` default to follow the viewer's OS theme, `"light"`, or `"dark"`) and `include_notes` (`false` by default to keep private notes out of audience shares; set `true` when the user wants offline browser `#presenter` dual-screen speaker notes).

### Finding & Editing an Existing Board
- If the user refers to a recent or existing Telluma board without giving a full file path, **always call `list_recent_boards` first** (with optional `query` filter) instead of scanning the filesystem.
- Call `inspect_board` before making edits. For structural checks, default compact mode suffices; **pass `include_full_content: true`** whenever you need exact untruncated `markdown`, `code`, `file`, `line_numbers`, `group_id`, or edge `from_side`/`to_side` before modifying copy or code.
- Apply incremental changes with `edit_board`—it supports `add_nodes`, `update_nodes` (including `image_path` replacement), `delete_nodes`, `add_edges`, `update_edges` (`label`/`from_side`/`to_side`), `delete_edges`, `add_frees`, `update_frees` (frame `title`/`style`, label `text`, bounds), `delete_frees`, `lock_groups`, `unlock_items`, and `set_steps` (preserving revisit steps). Pass `relayout` or call `relayout_board` if additions/deletions disturb spacing.

---

## Anti-AI-Template Writing & Visual Density Rules

### 1. Vary Rhythm—Never Clone One Skeleton Across Every Card
- **Do not** stamp `> Eyebrow + # H1 + 3–4 bullets` onto every single card. That uniform rhythm screams "AI slide deck".
- Mix card shapes so the audience's eye gets real pacing and contrast:
  - **Punchy thesis / metric card**: just `# One crisp takeaway` + 1 short supporting sentence (or a single highlighted number)—no bullets needed.
  - **Minimal comparison table**: 2–3 columns, 2–4 short rows for direct A-vs-B contrast.
  - **Focused code card**: 5–12 lines that prove the mechanism, paired with a plain spoken takeaway card or short sticky note.
  - **Tight bullet card**: 1 heading + 2–4 short lines when listing genuine parallel points.
- Use `> eyebrow` **sparingly**—only at real section turns or role changes, not as mechanical step numbering on every card.

### 2. Write Like a Human Speaker, Not a Brochure
- **Ban robotic bullet templates**: Avoid repeating `**Bold Keyword**: full explanatory sentence` across every bullet. Write direct, varied phrases a presenter would actually say out loud.
- **Cut hollow buzzwords**: Avoid generic filler ("赋能 / 闭环 / 全面升级 / 降本增效 / 深度解析", "seamlessly / leverage / empower / paradigm shift"). Replace abstractions with concrete nouns, real trade-offs, exact numbers, or specific system behavior.
- **One idea per card**: Keep every card scannable in 2–3 seconds (aim for ≤ 20 Chinese characters or ≤ 12 English words per bullet; scale total card count naturally to the topic rather than padding or cramming).

### 3. Use Card Types, Surfaces, Frames & Extended Markdown Purposefully
- `text` cards support:
  - **`surface`**: `"solid"` *(default filled card)*, `"outline"` *(transparent wireframe border for light contrast or secondary context)*, `"plain"` *(frameless bare typography directly on the canvas with zero play-mode box ring—great for bold chapter openers, bare thesis statements, or floating callouts)*, and `"callout"` *(soft tinted takeaway strip with a crisp 4px left accent bar for conclusions, rules, or warnings)*.
  - **`align`**: `"left"` *(default)* or `"center"` *(centers eyebrows, headings, and paragraphs—great for cover titles, quotes, or frameless `plain` headlines)*.
  - **Markdown**: `> eyebrow`, `# H1`, `## H2`, `### H3`, `---` divider, `| Col A | Col B |` + `| --- | ---: |` minimalist pipe tables, 2-level lists (`- ` / `  - `, `1. ` / `  1. `, `- [ ]` / `  - [x]` indented by 2 spaces or a Tab, freely mixable), `**bold**`, `*italic*`, `~~strikethrough~~`, `==highlight==`, `` `inline code` ``, `[label](https://...)` links, and bare `https://...` URLs.
  - Bare `https://...` URLs and Markdown links render cleanly as clickable compact pill badges—great for citing docs, repos, papers, or demos without ugly URL walls.
  - Use `==highlight==` sparingly on the single phrase that matters most (3–5 words).
  - Use `~~old approach~~` beside the new approach for instant contrast.
- `sticky` cards: Sharp questions, memorable quotes, or side-channel callouts (1–2 per board).
- `code` cards: Keep to **5–12 focused lines** with accurate `lang` (`python`, `typescript`, `javascript`, `rust`, `shell`, `json`), `title`, and `file`.
- `image` cards: Pass `image_path` to embed local images cleanly inside `.telluma` (and `edit_board.update_nodes.image_path` to swap images later), plus optional **`frame`**: `"none"` *(default)*, `"window"` *(minimal macOS 3-dot window header for UI screenshots & web demos)*, or `"polaroid"` *(warm instant-photo paper frame for storytelling photos & tangible artifacts)*.
- **Atomic mini-cards** *(mix with text/code/image cards to break visual monotony—never replace prose with walls of fake KPIs)*:
  - `stat` *(Metric Card)*: `label` (eyebrow) + `value` (hero tabular figure like `"120 FPS"`, `"3.2×"`, `"99.8%"`) + optional short `note`. Ideal for spotlighting 1–3 genuine benchmark or impact figures.
  - `bar` *(Minimal Comparison Bar)*: `title` + `items: [{ label, value, display? }]` (2–5 rows auto-normalized to the max value, highlighting the leader). Far scannier than a bullet list whenever comparing benchmarks, proportions, or latency.
  - `stamp` *(Stamp Badge)*: `text` (short 2–6 character tag like `"核心结论"`, `"VERIFIED"`, `"已踩坑"`), compact micro-tilted pill (`-4°`, default `accent` style, supports all 9 swatches). Use sparingly (1–2 per deck) as a punchy verdict or status stamp.
- **Subtle micro-tilt (`rotation`)**: Any card can take a gentle tilt like `-2.5` or `2.5` degrees (use sparingly on 1–2 highlights, Polaroids, stamps, or sticky notes so the canvas feels like tactile tabletop objects rather than rigid PowerPoint grids).

### 4. Multi-Template Selection & Restrained Color Semantics
Telluma ships **3 isomorphic visual templates** (each supporting Light & Dark modes, sharing the exact same 9 `card_styles` + 5 `frame_styles` slots and identical typography metrics so switching produces zero layout drift—always check `list_templates` for the live list):
- **`beige`** *(Warm Paper, default)*: Warm archival paper, soft corners, terracotta accent—ideal for storytelling, teaching walkthroughs, and general talks.
- **`slate`** *(Cool Technical)*: Crisp daylight gray / midnight dark canvas, tighter corners, cobalt-blue accent—ideal for software architecture, code reviews, benchmarks, and engineering postmortems.
- **`editorial`** *(Swiss Gallery)*: Clean white / obsidian canvas, razor corners, ink hairlines, vermilion accent—ideal for sharp manifestos, essays, product narratives, and design critiques.
- Pass `template` in `create_board` (or switch an existing board anytime via `edit_board.template`) to match the topic's natural tone rather than defaulting blindly to `beige`.

Across all templates, keep color semantics restrained:
- **Cards (`card_styles`)**:
  - Opening / cover card: `soft` + `size: "l"`.
  - Guiding question / takeaway note: `sticky`.
  - Standard content cards: `default` (clean primary surface—should remain the majority of cards).
  - Turning point / climax / key conclusion: `dark` or `accent` (**limit `accent` to 1–2 cards per board** so it stays a genuine focal point).
  - Low-saturation semantic accents (use only when contrasting meaningfully—avoid rainbow clutter):
    - `sage`: pros, success, outputs, recommended path;
    - `sky`: system modules, architecture, definitions;
    - `rose`: risks, bottlenecks, errors, counterexamples;
    - `lavender`: AI, prompts, mental models, external tools.
- **Semantic Grouping Frames (`frame_styles`)**:
  - Keep `default` as the calm neutral baseline for grouping.
  - Use `sage`, `sky`, `rose`, `lavender` selectively to separate **2–3 major thematic zones** (e.g., Input vs. Core Engine vs. Pitfalls).
  - Do not wrap every single card in a frame, and prefer neutral `default` cards inside tinted frames so colors stay calm and legible.

### 5. Meaningful Edges, Parallel Steps & Revisit Steps
- Connect cards only to show **causality, data flow, or decomposition**—never create a spiderweb of redundant arrows.
- Keep edge `label` short (1–4 words, e.g., `"triggers"`, `"feeds into"`, `"vs"`). Leave obvious transitions unlabeled.
- **Reveal parallel cards together**: Place 2–3 sibling cards (parallel modules or direct A-vs-B contrast) in the same sub-array of `steps`, optionally wrapped by a `frame`, so Telluma frames them together in one balanced viewport.
- **Revisit Steps (Refocus without re-hiding)**: A card key can intentionally appear again in a later `steps` entry (both in `create_board` and `edit_board.set_steps`). Telluma smoothly glides the camera back to refocus on that already-revealed card without hiding or re-animating it—ideal for **"overview map → deep dive into modules → revisit overview to connect the whole picture"**.

### 6. Step Names, Speaker Notes, Chapters & Top Progress Bar
- **`step_names`** *(optional)*: Pass concise readable names aligned with `steps` (e.g., `["Symptom", "KV Cache", "Benchmark"]`). These appear only inside Telluma's Play Order editor panel to make reordering effortless—they never clutter the playback screen.
- **`step_notes`** *(optional)*: Pass spoken presenter notes / voiceover prompts aligned with `steps` (editable in Telluma's bottom Speaker Notes bar and visible only to the presenter—also supported via `edit_board.set_step_notes`). When the user asks for a talking script or lecture notes, write natural spoken phrasing (transitions, examples, pacing cues) that **complements** the card rather than reading bullets verbatim.
- **`chapters` + `show_progress`**: For multi-part walkthroughs or video decks (typically 5+ steps), group contiguous steps into **3–5 short high-level `chapters`** (`[{ "title": "Background", "start_step": 0 }, { "title": "Core Idea", "start_step": 2 }, ...]`) and set `show_progress: true`. Telluma renders a restrained segmented hairline progress bar at the top showing only the current chapter title, synced 1:1 to offline HTML exports. For short 2–4 step boards, leave `show_progress: false`.
