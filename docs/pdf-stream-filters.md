# PDF stream filter coverage

Run `cargo test --locked --test pdf_stream_filters` from the repository root.
The [desktop checks](../.github/workflows/check.yml) also run this suite on
macOS and Windows as part of the normal Cargo tests.

The [tests](../tests/pdf_stream_filters/main.rs) generate small PDFs in memory.
Hayro reads serialized streams through the viewer's PDF parser. lopdf reads the
streams Ashina uses for editing. For formats the app only reads, the test suite
constructs encoded input and checks decoded bytes or pixels against the source.

| Filter | Encoding under test | Decoding and checks |
| --- | --- | --- |
| FlateDecode | Ashina's image and mask writer, lopdf compression, zlib levels 0–9 | Both readers, exact bytes, output limits, repeat compression, PNG export with alpha |
| LZWDecode | MSB-first weezl test encoder | Both readers, default and explicit EarlyChange 0 and 1, code-width transitions and dictionary resets |
| ASCIIHexDecode | Hex test encoder | Both readers, whitespace, odd final digit, end marker and invalid input |
| ASCII85Decode | Base-85 test encoder | Both readers, zero groups, partial groups, whitespace and overflow rejection |
| RunLengthDecode | Literal and repeat packet test encoder | Both readers, 128-byte boundaries, end marker and incomplete repeat packets |
| CCITTFaxDecode | Group 3 1-D and mixed test rows, fax Group 4 encoder | Hayro, both black polarities, packed rows and expanded grayscale |
| JBIG2Decode | Embedded generic regions using Group 4 MMR data | Hayro, exact packed and expanded pixels |
| DCTDecode | Ashina's Reduce File Size command, raw and Flate inputs | Hayro, dimensions, grayscale and RGB, size savings and a mean absolute error limit of four levels on smooth gradients |
| JPXDecode | Independently encoded OpenJPEG tiles, shuffled into new images | Hayro, lossless grayscale pixels in both JP2 and raw JPEG 2000 codestreams |
| Crypt | Ashina password protection and lopdf crypt methods | AES-256 PDF save, password rejection, open and unlock. Separate Identity, RC4, AES-128 and AES-256 method round trips |
| BrotliDecode | Brotli test encoder | lopdf extension only, exact bytes |

## Predictors and chains

The [predictor tests](../tests/pdf_stream_filters/predictors.rs) combine both
Flate and LZW with no prediction (1), TIFF horizontal differencing (2) and
PNG predictors 10 through 15. Cases include 1, 2, 4, 8 and 16 bits per sample,
one through four channels, row padding, wrapping arithmetic and mixed PNG
row tags. A rendering regression compares the pixels of a packed RGB image
with an uncompressed reference. See the [decoder patch](../vendor/hayro-syntax/ASHINA-PATCH.md).

Both readers decode an ASCII85 → Flate → RunLength chain. Hayro also gets
chains with per-filter `DecodeParms` arrays and null placeholders. The pinned
lopdf stream API reads a single parameter dictionary. Short filter names
are checked through Hayro. A separate regression ensures that reducing a
PDF preserves an image with an indirect filter name.

## Scope

The explicit stream entry `/Filter /Crypt` is unsupported by both generic
decoders. The suite checks rejection separately from document password
protection. Image tests cover selected codestreams. They do not establish
support for every JPEG 2000 profile or JBIG2 symbol dictionary. The generators
in the test directory add no export options to Ashina.

## Reproducing a larger run

Use a fixed seed to replay a run. The password test has a lower case count
because each case creates and unlocks an encrypted PDF.

```sh
PROPTEST_CASES=512 PROPTEST_RNG_SEED=20261213 cargo test --locked --test pdf_stream_filters -- --skip password_protection
PROPTEST_CASES=16 PROPTEST_RNG_SEED=20261213 cargo test --locked --test pdf_stream_filters password_protection
```

Proptest saves failing seeds in `*.regressions` next to the test source.
Keep the seed and add a small fixed example for any visible regression.

The [JP2 fixture](../tests/pdf_stream_filters/tiles.jp2) contains sixteen
2×2 tiles in an 8×8 grayscale image. For zero-based pixel coordinates its
value is `12 * (x // 2) + 48 * (y // 2) + 4 * (x % 2) + 8 * (y % 2)`.
To regenerate, write those bytes in row order after the binary PGM header
`P5\n8 8\n255\n`, then use OpenJPEG 2.5.4 with
`opj_compress -i tiles.pgm -o tiles.jp2 -t 2,2 -n 2 -r 1`.
Running the tests needs no external converter.
