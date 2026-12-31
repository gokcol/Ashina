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

## Checking graphics in Parallels

On a local Parallels desktop, Ashina tries hardware OpenGL through the
Parallels Metal driver. The guest can advertise DirectX 12 while exposing
only resource binding tier 1. On this configuration wgpu 27 selects Microsoft's
CPU renderer. OpenGL changes window presentation and composition only. PDF
rasterization, document edits and saved files follow the same code paths.

All active displays must use the Parallels WDDM adapter. Remote, mixed and
unrecognized desktops retain the existing wgpu path. Ashina checks for the
Parallels Metal renderer and desktop OpenGL 3.3 or later before creating the
viewer. If that setup fails, it tries DirectX 12 software rendering once.
After an interrupted accelerated session the next launch uses software until
a clean exit. To force software for troubleshooting, quit Ashina and set
`ASHINA_FORCE_SOFTWARE=1` in the launching process.

Use the [desktop frame probe](../benches/desktop_frames.rs) in a visible VM.
Build it once and run the executable printed by Cargo. Each run creates an
isolated profile and eight synthetic 120-page documents.

```powershell
cargo +1.93.1 bench --offline --locked --bench desktop_frames --no-run
# Set $probe to the executable path printed above.
& $probe --scripted --menus
& $probe --scripted --menus --reject-glow
& $probe --scripted --menus --force-software
& $probe --scripted --menus --auto-renderer
```

The first run uses the previous wgpu defaults. For the rejection test, require
both `rejected_valid_glow=true` and `backend=Dx12 device_type=Cpu`. For the
automatic run, confirm `backend=Glow` and a Parallels Metal renderer. The
optional `--glow-no-vsync` diagnostic requires the same validated renderer
and disables display sync for that benchmark only.

Use a warmup pair, then alternate the last two commands across six pairs.
Compare frame intervals and UI preparation across renderers. Only wgpu
reports a GPU completion callback. Frame intervals include scheduling and
presentation waits but do not measure physical input-to-display latency.
For a visual comparison add `--capture` to each warmup in separate empty
directories. Each writes one `synthetic.png` and refuses to overwrite it.

### Windows 11 ARM64 measurements

The [six-round comparison](performance/windows/parallels-arm64-graphics.json)
used Rust 1.93.1 on an M5 Pro with Parallels 27.1.0 at 120 Hz. The table
shows the median of each run’s 95th-percentile interval. Each of the six
possible orders of the three configurations ran once. The final timed set
had no retries. An earlier test with an idle VM had long waits and incomplete
runs, so keep Windows active when repeating the measurements.

| Action | Software | Automatic, synced | Diagnostic, unsynced |
| --- | ---: | ---: | ---: |
| Typing | 33.69 ms | 9.68 ms | 3.75 ms |
| Dragging | 37.80 ms | 10.03 ms | 2.08 ms |
| Scrolling | 41.83 ms | 9.78 ms | 1.48 ms |
| Switching tabs | 82.41 ms | 9.82 ms | 4.74 ms |

Automatic mode had zero gaps above 50 ms across 1,560 intervals. Software
had 378. UI preparation alone took up to 0.54 ms longer at p95 on the
accelerated path for some actions. The overall gain came from faster frames.
Median peak Windows process memory was 238.6 MiB in automatic mode and
408.7 MiB in software. These figures exclude memory the Mac uses for graphics.

The app keeps display sync enabled. Submitting frames faster than the
display refresh rate does not establish that they were displayed sooner.
The GPU captures matched exactly. For the 2400 × 1640 software versus GPU
capture, the mean absolute RGB difference was 0.008 on a 0–255 scale.
