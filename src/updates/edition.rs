//! Single source of desktop distribution identity and action destinations.
use super::Channel;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD: u32 = match u32::from_str_radix(env!("ASHINA_BUILD"), 10) {
    Ok(build) => build,
    Err(_) => panic!("Invalid Ashina build number"),
};
pub const DIRECT_VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), ".", env!("ASHINA_BUILD"));

pub const GITHUB_URL: &str = "https://github.com/gokcol/Ashina";
pub const RELEASES_URL: &str = "https://github.com/gokcol/Ashina/releases";
pub const STORE_URL: &str = "ms-windows-store://pdp/?ProductId=9MXR0WLW42XT";
pub const STORE_REVIEW_URL: &str = "ms-windows-store://review/?ProductId=9MXR0WLW42XT";
pub const STORE_WEB_URL: &str = "https://apps.microsoft.com/detail/9MXR0WLW42XT";
// The Apple pilot has no published product page. Only open the system Updates page.
pub const MAC_APP_STORE_URL: &str = "macappstore://showUpdatesPage";
pub const MAC_REVIEW_URL: Option<&str> = None;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    Direct,
    MicrosoftStore,
    MacAppStore,
    Sideloaded,
}

impl Edition {
    pub fn current() -> Self {
        // An unknown Windows identity must never expose GitHub installation links.
        super::installed_channel().map_or(Self::Sideloaded, Channel::edition)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Direct => "Direct download",
            Self::MicrosoftStore => "Microsoft Store edition",
            Self::MacAppStore => "Mac App Store edition",
            Self::Sideloaded => "Windows package",
        }
    }

    pub const fn can_check(self) -> bool {
        matches!(self, Self::Direct | Self::MicrosoftStore)
    }

    pub const fn check_label(self) -> &'static str {
        match self {
            Self::MacAppStore => "Open Mac App Store",
            _ => "Check for Updates…",
        }
    }

    pub const fn check_detail(self) -> &'static str {
        match self {
            Self::Direct => "Check GitHub releases",
            Self::MicrosoftStore => "Check through Microsoft Store",
            Self::MacAppStore => "Updates are managed by the App Store",
            Self::Sideloaded => "Install the Microsoft Store edition to receive updates",
        }
    }

    pub const fn update_url(self) -> Option<&'static str> {
        match self {
            Self::Direct => Some(RELEASES_URL),
            Self::MicrosoftStore | Self::Sideloaded => Some(STORE_URL),
            Self::MacAppStore => Some(MAC_APP_STORE_URL),
        }
    }

    pub const fn review_label(self) -> &'static str {
        match self {
            Self::Direct => "Star on GitHub",
            Self::MicrosoftStore => "Rate on Microsoft Store",
            Self::MacAppStore => "Rate on the Mac App Store",
            Self::Sideloaded => "",
        }
    }

    pub const fn review_detail(self) -> &'static str {
        match self {
            Self::Direct => "Open the project page",
            _ => "Share your experience",
        }
    }

    pub const fn review_url(self) -> Option<&'static str> {
        match self {
            Self::Direct => Some(GITHUB_URL),
            Self::MicrosoftStore => Some(STORE_REVIEW_URL),
            Self::MacAppStore => MAC_REVIEW_URL,
            Self::Sideloaded => None,
        }
    }
}

impl Channel {
    pub const fn edition(self) -> Edition {
        match self {
            Self::MacArm | Self::MacIntel | Self::Windows | Self::WindowsArm => Edition::Direct,
            Self::Store => Edition::MicrosoftStore,
            Self::MacAppStore => Edition::MacAppStore,
            Self::Sideloaded => Edition::Sideloaded,
        }
    }

    pub const fn installed_version(self) -> &'static str {
        match self.edition() {
            Edition::Direct => DIRECT_VERSION,
            _ => VERSION,
        }
    }
}

#[cfg(any(windows, test))]
fn store_eligible(name: &str, publisher: &str, store_signed: bool, development: bool) -> bool {
    // Partner Center retains the original package identity after the rename.
    store_signed
        && !development
        && name == "OrhanGkl.MyPDFOG"
        && publisher.eq_ignore_ascii_case("CN=A9F0208B-CC43-472D-AE82-9FE4556DC935")
}

#[cfg(windows)]
pub(super) fn store_package() -> anyhow::Result<Option<windows::ApplicationModel::Package>> {
    use windows::ApplicationModel::{Package, PackageSignatureKind};
    let package = Package::Current()?;
    let id = package.Id()?;
    let eligible = store_eligible(
        &id.Name()?.to_string_lossy(),
        &id.Publisher()?.to_string_lossy(),
        package.SignatureKind()? == PackageSignatureKind::Store,
        package.IsDevelopmentMode()?,
    );
    Ok(eligible.then_some(package))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_eligibility_requires_the_ashina_product_and_a_store_signature() {
        let id = "OrhanGkl.MyPDFOG";
        let publisher = "CN=A9F0208B-CC43-472D-AE82-9FE4556DC935";
        assert!(store_eligible(id, publisher, true, false));
        assert!(!store_eligible(id, publisher, true, true));
        assert!(!store_eligible(id, publisher, false, false));
        assert!(!store_eligible("Test", publisher, true, false));
        assert!(!store_eligible(id, "Test", true, false));
    }

    #[test]
    fn actions_are_bound_to_the_installed_distribution() {
        for c in [
            Channel::MacArm,
            Channel::MacIntel,
            Channel::Windows,
            Channel::WindowsArm,
        ] {
            assert_eq!(c.edition().review_url(), Some(GITHUB_URL));
            assert_eq!(c.edition().update_url(), Some(RELEASES_URL));
            assert!(c.edition().can_check());
            assert_eq!(c.installed_version(), format!("{VERSION}.{BUILD}"));
        }
        let store = Channel::Store.edition();
        assert!(store.can_check());
        assert_eq!(store.review_url(), Some(STORE_REVIEW_URL));
        assert_eq!(store.update_url(), Some(STORE_URL));
        for url in [STORE_WEB_URL, STORE_REVIEW_URL, STORE_URL] {
            assert!(url.ends_with("9MXR0WLW42XT"));
        }
        let apple = Channel::MacAppStore.edition();
        assert_eq!(apple.update_url(), Some("macappstore://showUpdatesPage"));
        assert!(!apple.can_check() && apple.review_url().is_none());
        let sideload = Channel::Sideloaded.edition();
        assert_eq!(sideload.update_url(), Some(STORE_URL));
        assert!(!sideload.can_check() && sideload.review_url().is_none());
    }
}
