# Contributing to Telluma

Thank you for your interest in contributing to Telluma!

## Engineering Principles

Telluma prioritizes simplicity, clarity, and maintainability:

1. **Clean solutions over layered patches**: Fix root causes directly rather than stacking fragile workarounds against GPUI or platform APIs.
2. **Keep pure logic decoupled from GPUI**: Modules under `src/model/`, `src/engine/`, and `src/i18n/` must not depend on `gpui` and should include unit tests.
3. **Keep platform code isolated**: OS-specific rendering and windowing belong strictly under `src/platform/`. Avoid `cfg(target_os = ...)` checks inside business logic or UI modules.
4. **Restraint in UI**: Keep the canvas distraction-free and interactions immediately intuitive.

## Development Setup

- macOS (Apple Silicon recommended) with Xcode Command Line Tools
- Rust stable toolchain (1.85+ for Rust `edition = "2024"`)

Note that `gpui` and `gpui_platform` are pinned to a specific Zed commit in `Cargo.toml`. When updating GPUI, bump both `rev` values together in a dedicated commit.

## Before Opening a Pull Request

Ensure your branch compiles cleanly with zero warnings and passes all unit tests:

```bash
cargo check --all-targets
cargo test --lib
```

For changes touching the updater HTTP client, you can also run the loopback integration test:

```bash
cargo test --lib -- --ignored
```

## Areas Where Contributions Are Especially Welcome

- **Cross-platform `src/platform/` backends** (Windows / Linux text rasterization, windowing, and shell integration)
- **Bug fixes & performance improvements** in canvas rendering, layout, or HTML export
- **Accessibility, keyboard shortcuts, and localization polish**

For major features or UX changes, please open an issue first to align on design before writing a large patch.

## License

By contributing to Telluma, you agree that your contributions will be licensed under the **GNU General Public License v3.0 or later** (`GPL-3.0-or-later`), as specified in [LICENSE](LICENSE).
