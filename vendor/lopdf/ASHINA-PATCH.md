# Ashina’s lopdf patch

This is the runtime source of lopdf 0.45.0 from crates.io, with the upstream MIT license, README and a normalized manifest without the upstream example, benchmark and integration test targets. The downloaded crate has SHA-256 `bfffda0fe1ab0157e1a13c14bebd3f28671f2fccb7922f0722ec53926e6922d3`. All three Ashina manifests patch that version. Transitive dependencies using other versions are unaffected.

- `src/document.rs` resolves the nearest inline or referenced page resources for font lookup, including dictionaries shared by a page tree. Cycle and depth checks bound the lookup.
- `src/encryption/algorithms.rs` returns the authenticated legacy user material after validating an owner password. It verifies the permissions block for both AES-256 roles and compares all four permission bytes.
- `src/encryption.rs` derives legacy keys from the verified user material, supports generating a new file key and user entry after a file ID change, and redacts the state’s debug output. The retained legacy material and encryption key use zeroizing storage.
- `src/reader.rs` requires an explicit password even when the user password is empty. It propagates object decryption failures. For a missing trailer it accepts only a bounded, unambiguous set of complete classic objects and a single, shallow page tree. Existing strict reads still require valid cross-references.

- `src/encodings/mod.rs` recognizes the UCS2 and UTF16 horizontal and vertical Unicode CMaps in the UniJIS, UniKS, UniGB and UniCNS families. It validates code units and writes font character codes without a byte-order mark. PDF metadata strings retain their normal encoding.

To evaluate an upstream upgrade, compare these files with the published source. Run the encryption, damaged input, save and mobile checks in [the reliability guide](../../docs/pdf-reliability.md) before replacing all three patches together. Preserve the explicit-password behavior even if the upstream library supports automatic empty-password opening.
