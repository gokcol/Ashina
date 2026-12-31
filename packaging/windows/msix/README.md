# Microsoft Store packaging

Ashina stays a native Rust desktop app. This package adds a Windows application
identity, Start menu artwork, PDF **Open with** registration, and Store-managed
installation/updates. It targets Windows 10 version 2004 (build 19041) or later,
and Windows 11, on x64 and ARM64. It does not change the default PDF application.

The MSIX pipeline is separate from the existing Inno Setup/portable downloads.
Its unsigned output is for **Partner Center submission**, not direct installation
from GitHub. Microsoft signs the Store-distributed package after certification.
Standalone releases require independent publisher signing and timestamp verification.

## Reserve the product identity

Create a Windows developer account in Microsoft Partner Center, reserve the app
name, then open **Product management → Product identity**. Copy these values
exactly into GitHub repository **Settings → Secrets and variables → Actions → Variables**:

| Repository variable | Partner Center value |
| --- | --- |
| `MSIX_IDENTITY_NAME` | Package/Identity/Name |
| `MSIX_PUBLISHER` | Package/Identity/Publisher (the complete `CN=…` value) |
| `MSIX_PUBLISHER_DISPLAY_NAME` | Package/Properties/PublisherDisplayName |
| `MSIX_DISPLAY_NAME` | Exact reserved app name, currently `Ashina PDF Editor` |

The workflow passes `MSIX_DISPLAY_NAME` to the script’s `-DisplayName` argument.
Use **Ashina PDF Editor** for the Store package and the English listing. Keep
the existing identity, publisher and application ID so installed copies can
update in place. Keep **Ashina** reserved on the same product. The Mac app
and direct Windows downloads retain the name Ashina.

## Build

In **Actions → Microsoft Store MSIX → Run workflow** select the release tag
or full commit SHA and choose the following options.

- **Mode** defaults to `test`. Choose `store` only after configuring the identity.
- **Architecture** defaults to `x64`. Choose `arm64` for a native ARM package or
  `both` to build separate packages on matching runners. Keep the Store identity
  and package version identical for both architectures. Check both reports before
  submitting any packages to the existing listing.
- **Package version** defaults to `version.txt` in this directory. Increase it
  for each release. An override must be at least the checked-in version.
  Keep the fourth component at zero.

Use native PowerShell and Rust for the selected architecture. For ARM64, add
`-Architecture arm64` to the packaging and test commands. The packaging checks
reject mismatched executable, OCR and translation architectures, a stale app
version, and a manifest that does not match the requested architecture.

On a Windows machine with Rust and the Windows SDK:

```powershell
# Clearly marked validation package; not a Store submission.
./scripts/package-msix.ps1 -TestIdentity

# Use the exact values copied from your own Partner Center product.
./scripts/package-msix.ps1 -IdentityName $identityName `
  -Publisher $publisher -PublisherDisplayName $publisherDisplayName -DisplayName 'Ashina PDF Editor'
```

The script builds the desktop executable and icon generator, produces DPI-aware
artwork and a resource index with MakePri, then uses MakeAppx with semantic
validation enabled. It unpacks the result and verifies the executable and identity
round trip. Outputs in `dist/msix` are the `.msix`, SHA-256 sidecar, and JSON build
metadata (identity, public `appVersion`, internal package `version`, source commit
and Windows SDK version). An existing
package is never overwritten. `-SkipBuild` is available when both binaries have
already been built with `cargo build --locked --release --bin ashina --example msix_assets`.

CI also checks missing/placeholder identities, invalid versions, XML escaping,
and output collisions. For test builds it signs a **temporary copy** with a one-day
self-signed certificate, installs/uninstalls that package on the Windows runner,
checks that an existing data file survives, and removes the certificate. That
signed copy and private key are never uploaded. These checks do not replace a
manual packaged-app review or Microsoft certification.

## Settings, stamps, and capability declarations

Ashina uses the default MSIX AppData and registry virtualization. It no longer
requests `unvirtualizedResources` or disables filesystem virtualization; this
addresses the November 2026 certification rejection under policy 10.6.3.
New settings, stamps, certificate references, recovery files and the file-open
mailbox are managed within the Store app's private data. Windows may expose
existing installer data through its normal AppData fallback, but ongoing sharing
with the portable/Inno edition is not guaranteed. Store-private data is removed
on uninstall. Save recovered documents and export custom artwork before removing
the app. PDFs saved in user-chosen document folders remain outside app data.
Installing or removing the Store edition does not delete existing installer data.

The only requested restricted capability is `runFullTrust`: the existing native
Win32/Rust PDF editor uses native file dialogs, GPU rendering and Windows
certificate APIs at the current user's privilege level. It does not request
administrator elevation. Include this explanation in the Store submission.

Microsoft reviews these declarations; packaging success is not Store approval.
The package does not bundle a certificate, user data, or a WebView runtime.

## Before submission

1. Build in `store` mode and check the artifact's identity and version JSON.
2. Test the packaged app on Windows: launch from Start, open PDFs with spaces and
   Unicode in their names, open another PDF while running, save a new copy, use
   custom stamps and certificate signing, and verify upgrade/uninstall behavior.
   Check coexistence with the installer version and that its existing data is
   unchanged. Use an isolated test machine/profile, not your only copy of user data.
3. Run the Windows App Certification Kit on the final package; review its report.
4. In Partner Center, create the submission and upload the `.msix` (an accepted
   upload format). Complete the listing, screenshots, privacy policy, age ratings,
   pricing/markets and the capability explanations above. Submit for certification
   only after those details are ready.

No workflow creates a developer account, purchases a service, publishes a Store
listing, or uploads to Partner Center automatically. Until the real identity is
configured and certification succeeds, this is packaging support, not a Store release.

## Microsoft references

- [Manual desktop packaging and MakePri](https://learn.microsoft.com/en-us/windows/msix/desktop/desktop-to-uwp-manual-conversion)
- [MakeAppx and semantic validation](https://learn.microsoft.com/en-us/windows/msix/package/create-app-package-with-makeappx-tool)
- [Virtualization and shared AppData](https://learn.microsoft.com/en-us/windows/msix/desktop/flexible-virtualization)
- [Package version rules](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/app-package-requirements)
- [Accepted submission formats](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/upload-app-packages)
- [Store signing and developer account requirements](https://learn.microsoft.com/en-us/windows/apps/publish/faq/get-started-with-the-microsoft-store)

The Windows process is `Ashina.exe`, and new Jump List items use the `ashina.exe` launch alias. The Store product, package identity and publisher, and application ID stay stable for upgrades. The previous `mypdf-og.exe` alias also points to `Ashina.exe` so old pinned Jump List items still work.
