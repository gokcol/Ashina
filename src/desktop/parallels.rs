//! Detect the Windows desktop driver, even when DX12 has selected Microsoft's
//! software renderer. A VM name or an installed but idle driver isn't enough.

struct Display {
    name: String,
    attached: bool,
    primary: bool,
    remote_or_mirrored: bool,
}

fn local_parallels_desktop(
    remote_session: bool,
    displays: impl IntoIterator<Item = Display>,
) -> bool {
    if remote_session {
        return false;
    }
    let mut found_primary = false;
    for display in displays {
        if !display.attached {
            continue;
        }
        // An app window can move between screens. Leave mixed desktops alone.
        if display.remote_or_mirrored
            || !display
                .name
                .eq_ignore_ascii_case("Parallels Display Adapter (WDDM)")
        {
            return false;
        }
        found_primary |= display.primary;
    }
    found_primary
}

#[cfg(windows)]
pub(super) fn is_parallels_display() -> bool {
    use windows_sys::Win32::{
        Graphics::Gdi::{
            DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICE_DISCONNECT,
            DISPLAY_DEVICE_MIRRORING_DRIVER, DISPLAY_DEVICE_PRIMARY_DEVICE, DISPLAY_DEVICE_RDPUDD,
            DISPLAY_DEVICE_REMOTE, DISPLAY_DEVICEW, EnumDisplayDevicesW,
        },
        UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTECONTROL, SM_REMOTESESSION},
    };

    // SAFETY: these metrics take no pointers and only query this session.
    let remote = unsafe {
        GetSystemMetrics(SM_REMOTESESSION) != 0 || GetSystemMetrics(SM_REMOTECONTROL) != 0
    };
    let displays = (0..).map_while(|index| {
        let mut device = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        // SAFETY: a null device name enumerates adapters. The initialized,
        // correctly sized output is writable for the duration of this call.
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), index, &mut device, 0) } == 0 {
            return None;
        }
        let flags = device.StateFlags;
        let end = device
            .DeviceString
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(device.DeviceString.len());
        Some(Display {
            name: String::from_utf16_lossy(&device.DeviceString[..end]),
            attached: flags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP != 0
                && flags & DISPLAY_DEVICE_DISCONNECT == 0,
            primary: flags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0,
            remote_or_mirrored: flags
                & (DISPLAY_DEVICE_REMOTE | DISPLAY_DEVICE_RDPUDD | DISPLAY_DEVICE_MIRRORING_DRIVER)
                != 0,
        })
    });
    local_parallels_desktop(remote, displays)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn primary() -> Display {
        Display {
            name: "Parallels Display Adapter (WDDM)".into(),
            attached: true,
            primary: true,
            remote_or_mirrored: false,
        }
    }

    #[test]
    fn accepts_local_parallels_screens_with_an_idle_software_adapter() {
        let secondary = Display {
            primary: false,
            ..primary()
        };
        let software = Display {
            name: "Microsoft Basic Render Driver".into(),
            attached: false,
            primary: false,
            ..primary()
        };
        assert!(local_parallels_desktop(false, [primary()]));
        assert!(local_parallels_desktop(
            false,
            [secondary, primary(), software]
        ));
    }

    #[test]
    fn requires_an_active_local_primary_display() {
        let inactive = Display {
            attached: false,
            ..primary()
        };
        let secondary = Display {
            primary: false,
            ..primary()
        };
        let mirrored = Display {
            remote_or_mirrored: true,
            ..primary()
        };
        assert!(!local_parallels_desktop(false, []));
        assert!(!local_parallels_desktop(false, [inactive, secondary]));
        assert!(!local_parallels_desktop(true, [primary()]));
        assert!(!local_parallels_desktop(false, [mirrored]));
    }

    #[test]
    fn rejects_unknown_hardware_and_mixed_desktops() {
        for name in [
            "",
            "Microsoft Basic Render Driver",
            "Parallels Remote Display",
            "Intel Arc",
        ] {
            let other = Display {
                name: name.into(),
                ..primary()
            };
            assert!(!local_parallels_desktop(false, [other]));
        }
        let gpu = Display {
            name: "NVIDIA GeForce".into(),
            primary: false,
            ..primary()
        };
        assert!(!local_parallels_desktop(false, [primary(), gpu]));
    }
}
