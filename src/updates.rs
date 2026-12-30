//! Release metadata only: no document access, executable downloads or installation.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::time::Duration;

mod edition;
pub use edition::*;

pub const CHANGELOG: &str = include_str!("../changelog.json");
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(not(all(target_os = "macos", feature = "mac-app-store")))]
const API: &str = "https://api.github.com/repos/gokcol/Ashina/releases?per_page=30";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub [u32; 4]);
impl Version {
    pub fn parse(value: &str) -> Option<Self> {
        // Public tags normally use vX.Y.Z. Also accept the family build
        // suffix, and the dotted fourth component used in package metadata.
        let value = value.strip_prefix('v').unwrap_or(value);
        let (release, build) = value.split_once("-build").unzip();
        let mut parts = release.unwrap_or(value).split('.');
        let mut version = [0; 4];
        for (i, slot) in version.iter_mut().enumerate() {
            let part = if i == 3 {
                build.or_else(|| parts.next()).unwrap_or("0")
            } else {
                parts.next()?
            };
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            *slot = part.parse().ok()?;
        }
        parts.next().is_none().then_some(Self(version))
    }
}

#[derive(Deserialize)]
pub struct Changelog {
    pub unreleased: Vec<String>,
    pub releases: Vec<Notes>,
}
#[derive(Deserialize)]
pub struct Notes {
    pub version: String,
    pub changes: Vec<String>,
}
pub fn changelog() -> Changelog {
    serde_json::from_str(CHANGELOG).expect("validated bundled changelog")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Channel {
    MacArm,
    MacIntel,
    Windows,
    WindowsArm,
    Store,
    MacAppStore,
    Sideloaded,
}
impl Channel {
    pub const fn windows() -> Self {
        if cfg!(target_arch = "aarch64") {
            Self::WindowsArm
        } else {
            Self::Windows
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::MacArm | Self::MacIntel => "GitHub · Mac",
            Self::Windows => "GitHub · Windows",
            Self::WindowsArm => "GitHub · Windows ARM64",
            Self::Store => "Microsoft Store",
            Self::MacAppStore => "Mac App Store",
            Self::Sideloaded => "Windows package",
        }
    }
    pub fn url(self) -> &'static str {
        self.edition().update_url().unwrap_or_default()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Available {
    /// The Store API reports availability, not the pending package's version.
    pub version: Option<String>,
    pub notes: String,
    pub url: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub channel: Channel,
    pub installed: String,
    pub available: Option<Available>,
}

impl Report {
    /// Revalidate a persisted result before displaying it or using its link.
    pub fn valid_for(&self, channel: Channel) -> bool {
        let Some(current) = Version::parse(channel.installed_version()) else {
            return false;
        };
        if self.channel != channel
            || !channel.edition().can_check()
            || Version::parse(&self.installed) != Some(current)
        {
            return false;
        }
        let Some(update) = &self.available else {
            return true;
        };
        if channel == Channel::Store {
            return update.version.is_none() && update.url == STORE_URL;
        }
        let Some(version) = update.version.as_deref().and_then(Version::parse) else {
            return false;
        };
        version > current && direct_destination(channel, &update.url) == Some(version)
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    published_at: Option<String>,
    body: Option<String>,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    state: String,
}

/// Both the API and the persisted cache are untrusted. A cached link cannot
/// swap the installer for a different architecture or another release asset.
pub fn valid_destination(channel: Channel, url: &str) -> bool {
    match channel.edition() {
        Edition::MicrosoftStore => url == STORE_URL,
        Edition::MacAppStore | Edition::Sideloaded => false,
        Edition::Direct => direct_destination(channel, url).is_some(),
    }
}

/// A matching GitHub asset identifies the release. It does not prove the
/// publisher of the executable, so the app opens the official release page.
pub fn windows_release_page(channel: Channel, asset: &str) -> Option<String> {
    if !matches!(channel, Channel::Windows | Channel::WindowsArm) {
        return None;
    }
    direct_destination(channel, asset)?;
    let (tag, _) = asset
        .strip_prefix(RELEASES_URL)?
        .strip_prefix("/download/")?
        .split_once('/')?;
    Some(format!("{RELEASES_URL}/tag/{tag}"))
}

fn direct_destination(channel: Channel, url: &str) -> Option<Version> {
    let (tag, name) = url
        .strip_prefix(RELEASES_URL)?
        .strip_prefix("/download/")?
        .split_once('/')?;
    let version = Version::parse(tag)?;
    matches_asset(tag, version, name, channel).then_some(version)
}

fn matches_asset(tag: &str, version: Version, name: &str, channel: Channel) -> bool {
    let number = tag.strip_prefix('v').unwrap_or(tag);
    let Some((product, rest)) = name.split_once('-') else {
        return false;
    };
    if product != "Ashina" && !(product == "MyPDF" && version.0[0] < 4) {
        return false;
    }
    let Some(suffix) = rest.strip_prefix(number) else {
        return false;
    };
    match channel {
        Channel::MacArm => matches!(suffix, ".dmg" | "-arm64.dmg" | "-universal.dmg"),
        Channel::MacIntel => matches!(suffix, "-intel.dmg" | "-x86_64.dmg" | "-universal.dmg"),
        Channel::Windows => matches!(suffix, "-Setup.exe" | "-windows-x64.zip"),
        Channel::WindowsArm => matches!(suffix, "-Setup-arm64.exe" | "-windows-arm64.zip"),
        Channel::Store | Channel::MacAppStore | Channel::Sideloaded => false,
    }
}

pub fn github_report(bytes: &[u8], channel: Channel, installed: &str) -> Result<Report> {
    ensure!(
        channel.edition() == Edition::Direct,
        "Only standalone copies can check GitHub releases."
    );
    ensure!(
        bytes.len() <= MAX_RESPONSE_BYTES,
        "Release response is too large"
    );
    let current = Version::parse(installed).context("Invalid installed version")?;
    let releases: Vec<Release> =
        serde_json::from_slice(bytes).context("Invalid GitHub release response")?;
    let mut missing_newer = false;
    let latest = releases
        .into_iter()
        .filter(|r| {
            !r.draft && !r.prerelease && r.published_at.as_ref().is_some_and(|d| !d.is_empty())
        })
        .filter_map(|r| {
            let version = Version::parse(&r.tag_name)?;
            let Some(asset) = r
                .assets
                .into_iter()
                .filter(|a| {
                    a.state == "uploaded"
                        && a.size > 0
                        && matches_asset(&r.tag_name, version, &a.name, channel)
                        && a.browser_download_url
                            == format!("{RELEASES_URL}/download/{}/{}", r.tag_name, a.name)
                })
                .min_by_key(|a| a.name.ends_with(".zip"))
            else {
                missing_newer |= version > current;
                return None;
            };
            Some((
                version,
                Available {
                    version: Some(
                        r.tag_name
                            .strip_prefix('v')
                            .unwrap_or(&r.tag_name)
                            .to_owned(),
                    ),
                    notes: r.body.unwrap_or_default().chars().take(30_000).collect(),
                    url: asset.browser_download_url,
                },
            ))
        })
        .max_by_key(|(v, _)| *v)
        .context("No published download is available for this platform yet")?;
    ensure!(
        !missing_newer || latest.0 > current,
        "A newer release exists but there is no compatible download yet. Please try again later."
    );
    Ok(Report {
        channel,
        installed: installed.into(),
        available: (latest.0 > current).then_some(latest.1),
    })
}

#[cfg(not(all(target_os = "macos", feature = "mac-app-store")))]
async fn github(channel: Channel) -> Result<Report> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("Ashina/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let mut response = client
        .get(API)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .context("Could not reach GitHub. Check your internet connection and try again.")?;
    if matches!(response.status().as_u16(), 403 | 429) {
        bail!("GitHub's request limit was reached. Please try again later.");
    }
    ensure!(
        response.status().is_success(),
        "GitHub could not provide update information."
    );
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            bytes.len() + chunk.len() <= MAX_RESPONSE_BYTES,
            "Release response is too large"
        );
        bytes.extend_from_slice(&chunk);
    }
    github_report(&bytes, channel, DIRECT_VERSION)
}

/// Local identity only. Never use a standalone download for a packaged app,
/// even if the Store service is temporarily unavailable.
#[cfg(target_os = "windows")]
pub fn installed_channel() -> Result<Channel> {
    use windows::Win32::{
        Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER},
        Storage::Packaging::Appx::GetCurrentPackageFullName,
    };
    let mut len = 0;
    // A null buffer asks Windows for the required length of the package name.
    match unsafe { GetCurrentPackageFullName(&mut len, None) } {
        APPMODEL_ERROR_NO_PACKAGE => Ok(Channel::windows()),
        ERROR_INSUFFICIENT_BUFFER => Ok(if edition::store_package()?.is_some() {
            Channel::Store
        } else {
            Channel::Sideloaded
        }),
        status => bail!(
            "Could not identify this Windows installation (code {})",
            status.0
        ),
    }
}

#[cfg(not(target_os = "windows"))]
pub fn installed_channel() -> Result<Channel> {
    Ok(
        if cfg!(all(target_os = "macos", feature = "mac-app-store")) {
            Channel::MacAppStore
        } else if cfg!(target_arch = "aarch64") {
            Channel::MacArm
        } else {
            Channel::MacIntel
        },
    )
}

/// Prepare on the UI thread so Store dialogs belong to the native app window.
pub type PendingCheck = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Report>> + Send>>;
pub fn prepare(_window: Option<isize>) -> Result<PendingCheck> {
    let channel = installed_channel()?;
    match channel.edition() {
        #[cfg(windows)]
        Edition::MicrosoftStore => prepare_store(_window),
        #[cfg(not(all(target_os = "macos", feature = "mac-app-store")))]
        Edition::Direct => Ok(Box::pin(github(channel))),
        _ => bail!("{}", channel.edition().check_detail()),
    }
}

/// Wait on a dedicated worker; no document or UI-thread work occurs here.
pub fn check_prepared(pending: PendingCheck) -> Result<Report> {
    wait_for_report(pending, CHECK_TIMEOUT)
}

fn wait_for_report(pending: PendingCheck, timeout: Duration) -> Result<Report> {
    #[cfg(target_os = "windows")]
    let _apartment = {
        use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                unsafe {
                    RoUninitialize();
                }
            }
        }
        Apartment
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        tokio::time::timeout(timeout, pending)
            .await
            .context("The update check timed out. Please try again.")?
    })
}

#[cfg(target_os = "windows")]
fn prepare_store(window: Option<isize>) -> Result<PendingCheck> {
    use windows::{
        Services::Store::StoreContext,
        Win32::{Foundation::HWND, UI::Shell::IInitializeWithWindow},
        core::Interface,
    };
    let package = edition::store_package()?.context(Edition::Sideloaded.check_detail())?;
    let v = package.Id()?.Version()?;
    let installed = format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision);
    let family = package.Id()?.FamilyName()?;
    let context = StoreContext::GetDefault()?;
    let owner = window.context("Open the Ashina window before checking Microsoft Store updates")?;
    // Called by the desktop UI thread while eframe owns this HWND. Initialize
    // the context and start the request here; only the async wait leaves it.
    unsafe {
        context
            .cast::<IInitializeWithWindow>()?
            .Initialize(HWND(owner as *mut _))?;
    }
    let operation = context.GetAppAndOptionalStorePackageUpdatesAsync()?;
    Ok(Box::pin(async move {
        let _context = context;
        // Stop the underlying WinRT operation too, before the worker deadline.
        let updates = match tokio::time::timeout(CHECK_TIMEOUT - Duration::from_secs(1), async {
            operation.clone().await
        })
        .await
        {
            Ok(result) => result.context(
                "Microsoft Store could not check for updates. Open Microsoft Store and try again.",
            )?,
            Err(_) => {
                let _ = operation.Cancel();
                bail!("Microsoft Store timed out. Please try again.");
            }
        };
        let mut available = false;
        // The WinRT iterator treats a failed read as the end of the list.
        // Propagate errors instead of reporting that the app is up to date.
        for index in 0..updates.Size()? {
            let update = updates.GetAt(index)?;
            if update.Package()?.Id()?.FamilyName()? == family {
                available = true;
                break;
            }
        }
        Ok(Report { channel: Channel::Store, installed, available: available.then(|| Available {
            version: None, notes: "Microsoft Store has an update for Ashina. View the new version and its release notes in the Store.".into(), url: STORE_URL.into(),
        }) })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Contacts the platform's live update service"]
    fn live_update_check() {
        let result = check_prepared(prepare(None).unwrap()).unwrap();
        println!("{}", serde_json::to_string_pretty(&result).unwrap());
    }
    fn release(v: &str, name: &str) -> serde_json::Value {
        serde_json::json!({
            "tag_name":v,"draft":false,"prerelease":false,"published_at":"2026-11-13", "body":"Fixed images",
            "assets":[{"name":name,"browser_download_url":format!("https://github.com/gokcol/Ashina/releases/download/{v}/{name}"),"state":"uploaded","size":100}]
        })
    }
    #[test]
    fn windows_actions_link_to_a_release_never_an_installer() {
        let asset = format!("{RELEASES_URL}/download/v4.0.5/Ashina-4.0.5-Setup.exe");
        assert_eq!(
            windows_release_page(Channel::Windows, &asset),
            Some(format!("{RELEASES_URL}/tag/v4.0.5"))
        );
        for channel in [Channel::Store, Channel::WindowsArm, Channel::MacArm] {
            assert!(windows_release_page(channel, &asset).is_none());
        }
        for bad in [
            asset.replace("github.com", "example.org"),
            format!("{asset}?next=other"),
            asset.replace("v4.0.5", "../v4.0.5"),
        ] {
            assert!(windows_release_page(Channel::Windows, &bad).is_none());
        }
    }

    #[test]
    fn versions_compare_numerically_and_reject_prereleases() {
        assert!(Version::parse("2.10.0") > Version::parse("2.9.9"));
        assert_eq!(Version::parse("v2.4.2"), Version::parse("2.4.2.0"));
        assert_eq!(
            Version::parse("v4.0.1-build341"),
            Some(Version([4, 0, 1, 341]))
        );
        for v in [
            "2.3",
            "2.3.1-beta",
            "-1.2.3",
            "2.3.4.5.6",
            "4.0-build340",
            "4.0.1-build",
            "4.0.1.0-build340",
        ] {
            assert!(Version::parse(v).is_none());
        }
    }
    #[test]
    fn only_newer_published_platform_assets_trigger_updates() {
        let mut draft = release("v9.0.0", "Ashina-9.0.0.dmg");
        draft["draft"] = true.into();
        let mut pre = release("v8.0.0", "Ashina-8.0.0.dmg");
        pre["prerelease"] = true.into();
        let mut unpublished = release("v7.0.0", "Ashina-7.0.0.dmg");
        unpublished["published_at"] = serde_json::Value::Null;
        let bytes = serde_json::to_vec(&vec![
            draft,
            pre,
            unpublished,
            release("v2.4.3", "MyPDF-2.4.3-Setup.exe"),
            release("v2.4.3", "MyPDF-2.4.3.dmg"),
            release("v2.4.2", "MyPDF-2.4.2.dmg"),
        ])
        .unwrap();
        let r = github_report(&bytes, Channel::MacArm, "2.4.2").unwrap();
        assert_eq!(r.available.unwrap().version.as_deref(), Some("2.4.3"));
        assert!(
            github_report(&bytes, Channel::MacArm, "2.4.3")
                .unwrap()
                .available
                .is_none()
        );
        assert!(
            github_report(&bytes, Channel::MacArm, "2.5.0")
                .unwrap()
                .available
                .is_none()
        );
        assert!(github_report(&bytes, Channel::MacIntel, "2.4.2").is_err());
        for channel in [Channel::Store, Channel::MacAppStore, Channel::Sideloaded] {
            assert!(github_report(&bytes, channel, "2.4.2").is_err());
        }
        assert_eq!(
            github_report(&bytes, Channel::Windows, "2.4.2")
                .unwrap()
                .available
                .unwrap()
                .version
                .as_deref(),
            Some("2.4.3")
        );
    }
    #[test]
    fn build_numbers_rank_within_a_release_and_regular_tags_still_work() {
        let check = |tag: &str| {
            let asset = format!("Ashina-{}.dmg", &tag[1..]);
            let bytes = serde_json::to_vec(&[release(tag, &asset)]).unwrap();
            github_report(&bytes, Channel::MacArm, "4.0.1.340")
                .unwrap()
                .available
                .is_some()
        };
        for older in ["v4.0.0.999", "v4.0.1", "v4.0.1-build339", "v4.0.1.340"] {
            assert!(!check(older));
        }
        for newer in ["v4.0.1.341", "v4.0.1-build341", "v4.0.2"] {
            assert!(check(newer));
        }
    }
    #[test]
    fn broken_release_information_never_reports_the_app_is_current() {
        let check = |bytes: &[u8]| github_report(bytes, Channel::Windows, "4.0.0");
        assert!(check(b"not JSON").is_err());
        assert!(check(&vec![b' '; MAX_RESPONSE_BYTES + 1]).is_err());
        let current = release("v4.0.0", "Ashina-4.0.0-Setup.exe");
        let next = release("v4.0.1", "Ashina-4.0.1-Setup.exe");
        let reject = |row: &serde_json::Value| {
            assert!(check(&serde_json::to_vec(&[row, &current]).unwrap()).is_err())
        };
        for url in [
            "https://example.com/payload.exe",
            "https://github.com/gokcol/Ashina/releases/download/v4.0.1/Ashina-4.0.1-Setup-arm64.exe",
            "https://github.com/gokcol/Ashina/releases/download/v4.0.0/Ashina-4.0.1-Setup.exe",
            "https://github.com/gokcol/Ashina/releases/download/v4.0.1/Ashina-4.0.1-Setup.exe?redirect=1",
            "https://github.com/gokcol/Ashina/releases/download/v4.0.1/../../payload.exe",
            "https://github.com/gokcol/Other/releases/download/v4.0.1/Ashina-4.0.1-Setup.exe",
        ] {
            let mut altered = next.clone();
            altered["assets"][0]["browser_download_url"] = url.into();
            assert!(!valid_destination(Channel::Windows, url));
            reject(&altered);
        }
        for (field, value) in [
            ("state", "new".into()),
            ("size", 0.into()),
            ("name", "setup.exe".into()),
        ] {
            let mut altered = next.clone();
            altered["assets"][0][field] = value;
            reject(&altered);
        }
        let mut missing = next.clone();
        missing["assets"] = serde_json::json!([]);
        reject(&missing);
        assert!(valid_destination(
            Channel::Windows,
            next["assets"][0]["browser_download_url"].as_str().unwrap()
        ));
        assert!(valid_destination(Channel::Store, STORE_URL));
        assert!(!valid_destination(Channel::Store, RELEASES_URL));
    }
    #[test]
    fn timed_out_checks_can_be_retried_on_a_new_worker() {
        let error = wait_for_report(Box::pin(std::future::pending()), Duration::from_millis(5))
            .unwrap_err();
        assert!(error.to_string().contains("timed out"));
        let report = Report {
            channel: Channel::Store,
            installed: "4.0.1.0".into(),
            available: None,
        };
        assert!(check_prepared(Box::pin(async { Ok(report) })).is_ok());
    }
    #[cfg(all(target_os = "macos", feature = "mac-app-store"))]
    #[test]
    fn apple_store_build_never_starts_an_independent_check() {
        assert_eq!(Edition::current(), Edition::MacAppStore);
        assert!(prepare(None).is_err());
    }
    #[test]
    fn cached_downloads_cannot_change_architecture_version_or_edition() {
        let tag = "v99.0.1";
        let bytes = serde_json::to_vec(&[release(tag, "Ashina-99.0.1-Setup.exe")]).unwrap();
        let mut report = github_report(&bytes, Channel::Windows, DIRECT_VERSION).unwrap();
        assert!(report.valid_for(Channel::Windows));
        assert!(!report.valid_for(Channel::WindowsArm));
        assert!(!report.valid_for(Channel::Store));
        report.available.as_mut().unwrap().version = Some("99.0.2".into());
        assert!(!report.valid_for(Channel::Windows));
        report.available.as_mut().unwrap().url =
            format!("{RELEASES_URL}/download/v99.0.2/Ashina-99.0.2-Setup-arm64.exe");
        assert!(!report.valid_for(Channel::Windows));
        report.available = None;
        report.installed = "1.0.0".into();
        assert!(!report.valid_for(Channel::Windows));
    }
    #[test]
    fn windows_uses_a_matching_portable_archive_only_when_setup_is_missing() {
        for (channel, arch, installer) in [
            (Channel::Windows, "x64", "Setup.exe"),
            (Channel::WindowsArm, "arm64", "Setup-arm64.exe"),
        ] {
            let zip = format!("Ashina-4.0.1-windows-{arch}.zip");
            let setup = format!("Ashina-4.0.1-{installer}");
            let mut r = release("v4.0.1", &zip);
            let chosen = |r: &serde_json::Value| {
                let bytes = serde_json::to_vec(&[r]).unwrap();
                github_report(&bytes, channel, "4.0.0")
                    .unwrap()
                    .available
                    .unwrap()
                    .url
            };
            assert!(chosen(&r).ends_with(&zip));
            r["assets"]
                .as_array_mut()
                .unwrap()
                .push(release("v4.0.1", &setup)["assets"][0].clone());
            assert!(chosen(&r).ends_with(&setup));
        }
    }
    #[test]
    fn windows_updates_keep_the_installed_architecture() {
        let mut both = release("v3.1.2", "Ashina-3.1.2-Setup.exe");
        both["assets"]
            .as_array_mut()
            .unwrap()
            .push(release("v3.1.2", "Ashina-3.1.2-Setup-arm64.exe")["assets"][0].clone());
        let bytes =
            serde_json::to_vec(&vec![both, release("v3.1.3", "Ashina-3.1.3-Setup.exe")]).unwrap();
        let arm = github_report(&bytes, Channel::WindowsArm, "3.1.1")
            .unwrap()
            .available
            .unwrap();
        assert_eq!(arm.version.as_deref(), Some("3.1.2"));
        assert!(arm.url.ends_with("Ashina-3.1.2-Setup-arm64.exe"));
        let x64 = github_report(&bytes, Channel::Windows, "3.1.1")
            .unwrap()
            .available
            .unwrap();
        assert_eq!(x64.version.as_deref(), Some("3.1.3"));
        assert!(x64.url.ends_with("Ashina-3.1.3-Setup.exe"));
        let arm_only =
            serde_json::to_vec(&vec![release("v3.1.2", "Ashina-3.1.2-Setup-arm64.exe")]).unwrap();
        assert!(github_report(&arm_only, Channel::Windows, "3.1.1").is_err());
    }
    #[test]
    fn bundled_notes_match_the_current_version() {
        let notes = changelog();
        assert!(
            notes
                .releases
                .iter()
                .any(|n| n.version == env!("CARGO_PKG_VERSION"))
        );
        for n in notes.releases {
            assert!(Version::parse(&n.version).is_some());
            assert!(!n.changes.is_empty());
        }
    }
}
