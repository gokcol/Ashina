# Windows ARM64 builds

The **Windows build** GitHub Actions workflow accepts `architecture: x64`,
`arm64`, or `both`. ARM64 uses a native Windows 11 Arm runner and Rust's
`aarch64-pc-windows-msvc` host toolchain. Leave `release` empty for a validation
build; artifacts remain attached to its workflow run.

ARM64 packages are named `Ashina-<version>-windows-arm64.zip` and
`Ashina-<version>-Setup-arm64.exe`, each with a SHA-256 checksum. The existing
x64 filenames remain unchanged. The ARM installer accepts ARM64 Windows only.
Standalone update checks retain the installed architecture and never offer an
x64 installer to the ARM64 app.

The application, bundled Tesseract executable and CTranslate2/SentencePiece DLL
are built for the same architecture and checked before packaging. English,
Turkish and German OCR models are unchanged. Translation models remain optional
downloads. The feature guide and dependency notices are included in both formats.

Validation runs the Rust tests on ARM64, checks DLL loading and ABI, rejects a
deliberately mismatched DLL, performs real OCR on a synthetic scanned PDF, and
translates synthetic text with one explicitly downloaded, checksum-verified
language pack. The real model checks use release-mode code, separate timed
download/inference steps, and print progress without document content. Verified
native dependencies are cached before later checks so a failed validation does
not discard their successful builds. No user documents or recordings are used.

For Windows on ARM in Parallels on Apple Silicon, use the ARM64 build. Ordinary
Intel/AMD Windows PCs need x64. Architecture alone does not solve graphics
compatibility: this build still uses the existing DirectX 12 renderer, which
can fall back to software when the VM cannot provide compatible acceleration.
Performance in Parallels must be measured separately.

Microsoft Store packaging remains x64; adding an ARM64 Store package is a
separate submission step. This workflow does not change the accepted Store
identity or the existing Store submission.

## Signing direct Windows releases

The Windows build workflow signs both architectures on a separate x64 runner.
The Rust build and test jobs receive no signing credentials. The upload job has
write access to release assets and does not check out or build application code.

Before the first signed release, configure a GitHub environment named
`windows-signing`, restricted to the `main` branch. Use a Microsoft Artifact
Signing public trust certificate profile. Grant the workload identity only
the certificate profile signer role on that profile. Federate GitHub Actions
with the subject `repo:gokcol/Ashina:environment:windows-signing` and the
Azure token exchange audience. See [Microsoft's action setup](https://github.com/Azure/artifact-signing-action).
Keep the test environment outside this trust relationship.

Set the following environment variables in GitHub. The workflow requires no
exported private key or client password.

| Name | Value |
| --- | --- |
| `AZURE_CLIENT_ID`, `AZURE_TENANT_ID`, `AZURE_SUBSCRIPTION_ID` | Identifiers for the federated workload and subscription |
| `WINDOWS_SIGNING_ENDPOINT` | Regional endpoint for the signing account |
| `WINDOWS_SIGNING_ACCOUNT`, `WINDOWS_SIGNING_PROFILE` | Signing account and public trust profile names |
| `WINDOWS_PUBLISHER_SUBJECT` | Exact subject of the expected publisher certificate as reported by PowerShell |

Create the release tag on the commit to ship and prepare a draft release.
Dispatch from `main` with a release tag `vX.Y.Z` matching Cargo. This builds
the tagged revision even if main has advanced. The workflow checks that the
commit belongs to main before building, verifies
publisher and timestamp on both the packaged app and installer, computes the
checksums, then checks the tag again just before upload. Existing assets are
never overwritten. Missing signing configuration stops direct publication.
Leaving the release input empty builds unsigned test artifacts only.
Microsoft Store submissions use the separate MSIX workflow.
