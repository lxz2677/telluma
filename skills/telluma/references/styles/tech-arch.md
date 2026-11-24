# Style Preset: Technical Architecture & Code Deep-Dive

Best for system architecture, codebase walkthroughs, RFCs, benchmarks, debugging stories, and engineering postmortems.

## Visual & Template Pairing
- **Default template**: `slate` *(Cool Technical — crisp gray/midnight surface, cobalt accent, tighter corners)*.
- **Preferred layout**:
  - `flow_vertical` for layered architectures, top-down module decompositions, and multi-card parallel layers;
  - `flow_horizontal` for pipelines, request lifecycles, and causal debugging chains.

## Signature Composition
- **Opening**: Concise `soft` overview card (`size: "l"`) or frameless `plain` headline stating the architecture goal or incident symptom.
- **Architecture zones**: Separate 2–3 major system tiers with semantic frames (`sky` for core modules, `sage` for outputs/verified paths, `rose` for bottlenecks/failure modes, `lavender` for external/AI services), keeping inner cards clean `default`.
- **Code + takeaway pairing**: Keep `code` cards focused (5–12 lines with accurate `lang`, `title`, and `file`) paired with a compact `callout` strip explaining the mechanism or invariant.
- **Screenshots & benchmarks**: Wrap UI/terminal captures in `image` cards with `frame: "window"`; present latency, throughput, or comparison figures with `stat` and `bar` widgets instead of walls of bullet text.
- **Restraint**: Keep `rotation` at `0°` on technical cards (save tilt only for an occasional `stamp` like `"ROOT CAUSE"` or `"VERIFIED"`).

## Playback Pacing
- Start from the system map or symptom, step through each subsystem, and add a **revisit step** back to the architecture anchor card before concluding.
- Label major phases with `chapters` (`show_progress: true`) and concise `step_names` for easy live navigation.
