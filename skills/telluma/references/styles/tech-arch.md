# Style Preset: Technical Architecture & Code Deep-Dive

Best for system architecture, codebase walkthroughs, RFCs, benchmarks, debugging stories, and engineering postmortems.

## Visual & Template Pairing
- **Default template**: `slate` *(Cool Technical — crisp gray/midnight surface, cobalt accent, tighter corners)*.
- **Preferred layout**:
  - `story_map` *(default for 5+ steps)*: Anchor the system map or incident timeline along a clear trunk, branch deep-dives (`code`, flamegraphs, root-cause callouts) to `above_right` / `below`, and group subsystems into distinct canvas quadrants;
  - `chapter_map` for long multi-phase RFCs/postmortems (balanced 16:9 overview map);
  - `flow_vertical` or `flow_horizontal` only for compact 3–5 step layer stacks or short pipelines.

## Signature Composition
- **Opening**: Concise `soft` overview card (`size: "l"`) or frameless `plain` headline stating the architecture goal or incident symptom.
- **Architecture zones**: Separate 2–3 major system tiers with semantic frames (`sky` for core modules, `sage` for outputs/verified paths, `rose` for bottlenecks/failure modes, `lavender` for external/AI services), keeping inner cards clean `default`.
- **Varied technical shots**: Mix `hero_top` (wide architecture/terminal screenshot or overview strip above + 2–3 subsystem cards below), `hero_left` / `hero_right` (`code` block of 5–12 lines paired with stacked `callout` invariant + `stat`), and `grid` (4-card trade-off matrix)—never repeat the same 2-column row across every step.
- **Screenshots & benchmarks**: Wrap UI/terminal captures in `image` cards with `frame: "window"` (let wide captures stand solo at `w: 760`–`840` when dense); present latency, throughput, or comparison figures with `stat` and `bar` widgets instead of walls of bullet text.
- **Restraint**: Keep `rotation` at `0°` on technical cards (save tilt only for an occasional `stamp` like `"ROOT CAUSE"` or `"VERIFIED"`).

## Playback Pacing
- Start from the system map or symptom, branch into each subsystem, and add a **revisit step** back to the architecture anchor card before branching to the next tier or concluding.
- Label major phases with `chapters` (`show_progress: true`) and concise `step_names` for easy live navigation.
