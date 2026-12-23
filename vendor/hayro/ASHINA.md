# Local Hayro renderer

Based on the hayro 0.8.0 crate at upstream commit `ea9c81dc70cde40c64205986fdcfcd481fe934d8`. Cargo uses this source for desktop, Android and iPad. The Apache 2.0 and MIT licenses are included. The normalized crate manifest omits the unused example.

The changes in `lib.rs`, `image.rs` and `image_cache.rs` reuse the prepared pixels immediately before compositing. The original decoder, resize filter, premultiplication and draw path still produce the pixels. Cache hits apply the decoder and resize transforms to the current placement in the same order as a fresh draw. An alpha mask with a different size or interpolation takes the existing multi-pass path.

The companion patches in hayro-syntax and hayro-interpret supply a per-parse ID and the indirect object number and generation for eligible images. Page-dependent colour spaces, transfer functions, inline images, stencils and Type 3 glyph images bypass reuse. Dictionary hashes alone do not identify image data.

Keep the byte limits and second-use admission tests in `tests/image_cache.rs` and the viewer and export checks in `tests/viewer_memory.rs` when updating the dependency.
