# Reviewed desktop baselines

## Desktop dialogs

The 3.8.6 dialog references in `dialogs/` cover the details editor and Save Changes in Studio light and dark. They use bundled fonts so the same references can run on macOS and Windows. These are test images of synthetic documents. The tests do not capture the user's screen.

```sh
cargo test --locked --bin ashina dialogs_fit_all_themes_and_desktop_scales
ASHINA_UI_CAPTURES="$PWD/artifacts/dialogs" cargo test --locked --bin ashina reviewed_dialog_screenshots -- --ignored --nocapture
```

The layout test checks button bounds and overlap in Settings, details and Save Changes at 720 × 480 logical points. It uses platform fonts, five styles, both appearances and 100%, 125%, 150% and 200% display scaling. The separate image test compares four rendered views with the reviewed references. The desktop checks workflow uploads captures on failure. Review changes visually before replacing a reference.

## Drawing menu

These drawing context-menu captures were reviewed on Apple Silicon macOS with MyPDF 1.11.2 (build 121). They cover the compact menu, icon/shortcut columns and page/inspector arrangement in light and dark appearance. They are synthetic documents, not user files.

The harness waits for document/inspector work, explicitly returns the context scene to the top of page 1, and advances virtual time past popup and scrollbar animations before capturing. This prevents variable loading-frame counts from changing the reading anchor or recording a partially transparent menu. The captures use the real UI and its normal animations, with no production styling overrides.

Run from the repository root with an isolated profile (use `dark` for the other appearance):

```sh
MYPDF_DATA_DIR="$PWD/artifacts/visual-check/profile" \
MYPDF_PREVIEW_DIR="$PWD/artifacts/visual-check/light" \
MYPDF_PREVIEW_THEME=light \
MYPDF_PREVIEW_ONLY=ContextDrawing \
MYPDF_PREVIEW_BASELINE="$PWD/tests/visual-baselines/light" \
cargo test --locked --bin ashina native_visual_preview -- --ignored --nocapture
```

The check compares decoded pixels; it tolerates small rasterization differences and fails if more than 0.5% of pixels differ by over 16 channel values. Fonts and OS rendering can affect results. Inspect any mismatch before deciding whether it is a regression or an intentional platform/layout change. Baselines must never be updated automatically merely to make a failing test pass.

All 67 scene setups also run independently with content/state assertions. Set `MYPDF_PREVIEW_VALIDATE_ONLY=1` to validate those setups without expensive screenshot rasterization; do not set a baseline directory in that mode.
