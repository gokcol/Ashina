# Ashina's Hayro syntax patch

Source is the crates.io release of `hayro-syntax` 0.8.0, upstream commit
`ea9c81dc70cde40c64205986fdcfcd481fe934d8`. The archive SHA-256 is
`6cdc818d8d265dcb42081d488f7599df4f73fb79e9d347ecedcd3c23809d2026`.
The original MIT and Apache 2.0 licenses are included.

The predictor fix is in `src/filter/lzw_flate.rs`. The generic
predictor loop previously consumed complete groups, then advanced by the
number of whole bytes written. In a two-column, two-bit RGB image this
advanced by one byte for a two-byte row. The next row overwrote the first.
The same grouping could drop the last byte of a PNG row with a partial group.

The patch calculates the packed stride with checked arithmetic. Each TIFF
row uses exactly the declared number of samples and preserves padding. Each
PNG row processes every byte, even if the stride is not a multiple of the
rounded bytes per pixel. The optimized byte-aligned path stays in place.

Ashina caps each Flate (zlib, raw and fallback), LZW, run-length and ASCII
filter output at 256 MiB. Limit errors never return a partial expansion.
`src/object/stream.rs` shares the image checks with `hayro-interpret`. Both
declared dimensions and codec dimensions (JPEG, JPEG 2000, JBIG2 and CCITT)
must fit 67,108,864 pixels and 256 MiB per expanded sample buffer. These
are per-buffer limits. Decoders may also need scratch space. Page content
is capped at 256 MiB across all streams, including separators, and an
undecodable member invalidates the concatenation to avoid partial exports.
Filter unit tests use tiny budgets, and [application tests](../../tests/pdf_stream_filters/budgets.rs)
check the boundaries without allocating large images.
The local Cargo.lock pins the standalone filter tests for both decoding
backends. The app and mobile bridges continue to use their own lockfiles.

The changes in `src/pdf.rs` and `src/xref.rs` make the default renderer entry
point report password protection even when an empty user password works.
This sends the file through the same explicit permission checks as other
protected documents. See `tests/reliability/security.rs`.

When upgrading Hayro, run `cargo test --locked --test pdf_stream_filters --test reliability`
against the upstream decoder. Remove the desktop, Android and iPad Cargo
patches together once the upstream version passes the regression cases.
