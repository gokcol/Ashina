# MyPDF local patch

Upstream: hayro-interpret 0.8.0, licensed under MIT or Apache-2.0 (original license files retained).

`StandardFontBlob::name_to_glyph` prefers a known glyph name's Unicode cmap mapping for OpenType substitute fonts, then falls back to the POST table for custom names. Some installed Times New Roman fonts repeat the POST name N or assign it to a different glyph; name-only lookup could render a dotted I instead of N. This also handles valid uniXXXX/uXXXXX glyph names through the interpreter's existing glyph-name decoder.

Embedded font handling and CFF/Symbol/Dingbats lookup are unchanged. The regression is in `tests/render_font_fallback.rs`.

`OutlineGlyph::font_name` also exposes the original PostScript font name through the existing font variants, including standard Type1/nonembedded fonts. MyPDF uses this metadata to retain clipboard font styling and to require an exact font identity before verifying a damaged ligature mapping against local glyph outlines. These accessors do not change rendering or the embedded font bytes. Clipboard extraction regressions are in `tests/viewer_copy.rs`.

The text device now receives the writing direction of a glyph run, the font’s vertical advances, and an optional callback with inline `ActualText` bytes. Ashina uses these for column geometry and logical text ordering. Other devices may ignore the callback. The desktop round trips in [multilingual.rs](../../src/desktop/tests/multilingual.rs) exercise these additions.

In `src/x_object/image.rs` and `src/x_object/decode/mod.rs`, images and masks use the shared Hayro syntax pixel and buffer limits. The expanded payload must be nonempty and may be short by at most 32 bytes or one eighth of the expected bytes, whichever is larger. Small truncations retain the upstream padding behavior. Row padding counts toward the expected byte size, excess bytes are discarded before copying and 16-bit sample scratch buffers have their own byte check. Invalid images report the existing image decode warning.
