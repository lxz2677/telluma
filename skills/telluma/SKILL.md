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

Your job is to use the **Telluma MCP tools** to produce **clear, restrained, visually refined** standard `.telluma` boards. Never hand-craft `.telluma` ZIP archives or internal `document.json` files directly.

> **Content Language**: Write all card titles, body text, edge labels, and frame titles in the **same language the user is speaking** (e.g., Chinese if the user writes in Chinese, English if in English).

---

## Standard 4-Step Workflow

### 1. Discover Live Capabilities First (`list_templates`)
Always call `list_templates` before creating your first board in a session. Read the live template definitions, card styles (`card_styles`), node kinds, supported code languages, Markdown syntax, and `layout_modes` from the response instead of guessing style IDs from memory.

### 2. Plan the Narrative Arc, Layout, and Pacing
- Classic 5-beat teaching arc:
  **Opening Hook (`size: "l"`) → Core Problem / Tension → Structured Breakdown (parallel cards grouped into one step + optional `frame`) → Core Mechanism / Short Code Example → Summary & Takeaway**.
- Choose `layout` intentionally to match both the content shape and Telluma's **16:9 widescreen** playback viewport:
  - `flow_vertical`: Top-to-bottom progression where cards inside a multi-card step sit **side-by-side horizontally**—strongly recommended whenever the deck has multi-card comparison/branch/parallel-module steps (2–3 rich cards revealed together), as well as layered architectures and top-down decompositions, because side-by-side cards fill the 16:9 screen much larger and keep arrows non-crossing.
  - `flow_horizontal` *(default)*: Left-to-right progression—best for workflows, tutorials, timelines, and causal chains made mostly of single-card steps (or very compact 2-card steps). Avoid stacking tall 4+ bullet cards vertically in one step under `flow_horizontal`, or split them into sequential steps / switch to `flow_vertical`.
  - `radial`: **360° center-outward diffusion**—Step 0 sits dead-center at `(0, 0)` and subsequent steps radiate clockwise around an ellipse with automatic collision avoidance and 16:9-optimal multi-card packing. Best for "one core concept with N pillars / perspectives / comparisons / feature overview".
  - `manual`: Only when the user explicitly requests exact coordinates or fine-grained manual positioning.

### 3. Choose the Save Path Deliberately (`create_board`)
You control the exact output file location via the `path` parameter (parent directories and the `.telluma` extension are created automatically). Follow this priority order and **always pass an absolute path** so saving never depends on the MCP server process's working directory:
1. **User-specified path**: If the user names a folder or filename, save there exactly.
2. **Active project / workspace directory**: When working inside a project workspace, default to saving inside that project—for example `<workspace_root>/<descriptive-topic-name>.telluma`, or inside an existing boards/slides/docs subfolder if the project already organizes presentations there.
3. **Global fallback**: Only when there is no active project workspace, default to `~/Documents/<descriptive-topic-name>.telluma`.

When calling `create_board`:
- Assign short semantic `key` identifiers (e.g., `"intro"`, `"brain"`, `"code_loop"`) to wire `edges`, `frees`, and `steps`.
- Omit `x` and `y` unless using `manual` layout—Telluma measures real CoreText heights on macOS and guarantees zero card overlap.
- Use `wrap_nodes: ["key1", "key2"]` on `frame` elements so Telluma automatically wraps the group tightly, and optionally set `style` (`default`, `sage`, `sky`, `rose`, `lavender`) to distinguish thematic zones cleanly.
- Use `above_node` / `below_node` on `label` elements and `around_node` on `ellipse` elements for automatic anchoring.

### 4. Deliver, Open, or Export
- After `create_board`, call `open_in_telluma` if the user wants to review, tweak, or rehearse in the desktop Telluma app.
- If the user wants a standalone shareable deck for any browser/tablet/phone, call `export_html` (save the `.html` next to the `.telluma` file unless the user specifies another `output_path`).

### Finding & Editing an Existing Board
- If the user refers to a recent or existing Telluma board without providing a full file path, **always call `list_recent_boards` first** (with optional `query` filter) instead of scanning the filesystem.
- Before modifying any board, call `inspect_board` to read existing node UUIDs, text previews, edges, and `steps`. Then apply incremental changes with `edit_board`. If additions/deletions disturb spacing, pass `relayout` in `edit_board` or call `relayout_board`.

---

## Visual & Information Density Rules

### 1. One Idea Per Card—No Walls of Text
- Keep each `text` card to **1 main heading + 3–4 crisp bullets** (aim for ≤ 20 Chinese characters or ≤ 12 English words per bullet).
- Never dump an entire article into one card; split dense topics into paced cards that audiences can scan in 2–3 seconds.
- Aim for **6–12 cards across 5–9 playback steps** for a typical explanation (scale proportionally for deeper topics).

### 2. Use Card Types & Extended Markdown Purposefully
- `text` cards support: `> eyebrow tag`, `# H1`, `## H2`, `### H3`, `---` divider, `| Col A | Col B |` + `| --- | ---: |` minimalist pipe tables, 2-level lists (`- ` / `  - ` bullet list, `1. ` / `  1. ` ordered list, `- [ ]` / `  - [x]` checklist—nested items indented by 2 spaces or a Tab, freely mixable across levels), `**bold**`, `*italic*`, `~~strikethrough~~`, `==highlight==`, `` `inline code` ``, `[label](https://...)` links, and bare `https://...` URLs.
  - Use `> eyebrow` to signal role or phase (e.g., `> Problem`, `> Step 1`, `> Architecture`).
  - Use `==highlight==` sparingly on the single most important phrase (3–5 words).
  - Use `~~old approach~~` beside the new approach for instant contrast.
- `sticky` cards: Great for opening questions, sharp quotes, or callout insights (use 1–2 per board).
- `code` cards: Keep to **5–12 focused lines** that prove the point. Always set `title`, `file`, and an accurate `lang` (`python`, `typescript`, `javascript`, `rust`, `shell`, `json`).
- `image` cards: If the user supplies a local image file, pass `image_path` so Telluma embeds it cleanly inside the `.telluma` archive.

### 3. Restrained Color Semantics (Verify via `list_templates`)
For the built-in `beige` template's 9-color paper palette:
- Opening / cover card: `soft` + `size: "l"`.
- Guiding question / takeaway note: `sticky`.
- Standard content cards: `default` (clean white).
- Turning point / climax / summary: `dark` or `accent` (**limit `accent` to 1–2 cards per board** so it stays a true focal point).
- Low-saturation semantic accents (use only when grouping/contrasting meaningfully—avoid rainbow clutter):
  - `sage` (green): pros, success, outputs, recommendations;
  - `sky` (blue): system modules, architecture, definitions;
  - `rose` (red): risks, bottlenecks, errors, counterexamples;
  - `lavender` (purple): AI, prompts, mental models, external tools.

### 4. Meaningful Edges & Step Pacing
- Connect cards only to show **causality, flow, or decomposition**—never create a spiderweb of redundant arrows.
- Keep edge `label` short (1–4 words, e.g., `"triggers"`, `"feeds into"`, `"vs"`). Leave obvious transitions unlabeled.
- **Reveal parallel cards together**: When 2–3 sibling cards represent parallel modules or a side-by-side comparison, place them in the same sub-array of `steps` (and optionally wrap them with a `frame` via `wrap_nodes`) so Telluma reveals them together in one balanced viewport.

### 5. Step Names, Chapters & Top Progress Bar
- **`step_names`** *(optional)*: Pass concise readable names aligned with `steps` (e.g., `["Problem", "KV Cache", "Benchmark"]`). These appear only inside Telluma's Play Order editor panel to make editing/reordering clear—they never clutter the playback screen.
- **`chapters` + `show_progress`**: For multi-part walkthroughs or video decks (typically 5+ steps), group contiguous steps into **3–5 short high-level `chapters`** (`[{ "title": "Background", "start_step": 0 }, { "title": "Core Idea", "start_step": 2 }, ...]`) and set `show_progress: true`. Telluma renders a restrained, template-styled segmented hairline progress bar at the top showing only the current chapter title (never duplicating step names or slide counters), synced 1:1 to offline HTML exports. For short 2–4 step boards, leave `show_progress: false`.
