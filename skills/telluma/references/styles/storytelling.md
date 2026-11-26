# Style Preset: Storytelling, Teaching & Product Training

Best for talks, software/platform training, tutorials, case studies, product walkthroughs, and concept explanations where warmth, clarity, and cinematic spatial flow matter most.

## Visual & Template Pairing
- **Default template**: `beige` *(Warm Paper — soft corners, terracotta accent)*.
- **Preferred layout**:
  - `story_map` *(default)*: Choreograph a living 2D journey—drop an opening hook `below` the cover, march the main flow `right`, branch concrete examples/screenshots/side tips `above_right` or `below`, and shift new chapters into fresh canvas territory;
  - `chapter_map`: Zero-config serpentine 2D map for 8–20 step multi-chapter courses so the overview reads like a rich 16:9 curriculum map;
  - `radial`: Only when introducing 1 central concept with 3–6 parallel pillars.

## Signature Composition & Shot Variety
- **Opening**: Warm `soft` cover card (`size: "l"`), followed by a tilted `sticky` card (`rotation: -2.0`, `dir: "below"`) posing a guiding question or training goal.
- **Vary every 1–2 shots (never clone left-image / right-text)**:
  - **Solo hero screenshot**: Use a single wide `image` card (`w: 760`–`860`, `frame: "window"` for UI captures or `"polaroid"` for tangible moments) with concise caption Markdown—let the screen breathe without forcing a companion text card;
  - **Asymmetric 1+2 shots**: Alternate `arrange: "hero_left"` and `"hero_right"` (hero screenshot + 2 compact cards stacked on the side, e.g., steps + `sticky` pitfall), or use `"hero_top"` (wide screenshot/banner above + 2–3 concise cards side-by-side below);
  - **Progressive 2-step walkthrough**: Reveal the full interface screenshot alone first, then glide to an adjacent `callout` / checklist / `sticky` step explaining what to click and avoid;
  - **Breathing & summary beats**: Separate chapters with `surface: "plain"` + `align: "center"` + `size: "l"` bare section titles, compact Markdown checklists/tables, and selective `stat` / `bar` / `stamp` (`-4°`) verdict beats.
- **Grouping frames**: Use calm `default` or low-saturation `sage` / `sky` / `rose` frames for 2–3 major zones—never wrap every card.

## Playback Pacing
- Alternate close-up single-card beats with 2–3 card composite shots so camera zoom breathes naturally.
- Use a **revisit step** mid-way or near the end to glide back to the overview/opening map and anchor learners in the big picture.
- For decks with 5+ steps, group into 3–5 short `chapters` and enable `show_progress: true`.
