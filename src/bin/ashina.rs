#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use mypdf_milestone0::updates::{BUILD, VERSION};
use std::io::Write;
use std::panic::{UnwindSafe, catch_unwind};
use std::process::ExitCode;

#[path = "../desktop/mod.rs"]
mod desktop;

fn main() -> ExitCode {
    // The default hook prints the payload and possibly a backtrace *before*
    // catch_unwind, even for errors handled by PDF workers. Neither is safe to
    // log. Don't enter the window system or touch documents from a panic hook.
    std::panic::set_hook(Box::new(|_| {
        let _ = writeln!(
            std::io::stderr(),
            "Ashina {VERSION} (build {BUILD}) internal error"
        );
    }));
    let Err(title) = run_gui(run) else {
        return ExitCode::SUCCESS;
    };

    // Only after the event loop has returned or unwound. The native dialog
    // might itself be unavailable, e.g. when the window system failed to start.
    let message = format!(
        "Reopen Ashina. To check for unsaved changes, choose View → Document Recovery. \
         Recent edits may be missing.\n\nAshina {VERSION} (build {BUILD})"
    );
    let _ = writeln!(std::io::stderr(), "{title}\n{message}");
    let _ = catch_unwind(|| {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(title)
            .set_description(message)
            .set_buttons(rfd::MessageButtons::Ok)
            .show()
    });
    ExitCode::FAILURE
}

fn run_gui(run: impl FnOnce() -> eframe::Result + UnwindSafe) -> Result<(), &'static str> {
    match catch_unwind(run) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(eframe::Error::Wgpu(_))) => Err("Ashina encountered a graphics error"),
        #[cfg(windows)]
        Ok(Err(
            eframe::Error::OpenGL(_)
            | eframe::Error::Glutin(_)
            | eframe::Error::NoGlutinConfigs(..),
        )) => Err("Ashina encountered a graphics error"),
        Ok(Err(eframe::Error::AppCreation(_))) => Err("Ashina couldn’t start"),
        Ok(Err(_)) => Err("Ashina encountered a window error"),
        Err(_) => Err("Ashina stopped unexpectedly"),
    }
}

fn run() -> eframe::Result {
    let request = match desktop::open_with::launch_request(std::env::args_os().skip(1).collect()) {
        Ok(request) => request,
        Err(error) => {
            eprintln!("{error}");
            return Ok(());
        }
    };
    if desktop::open_with::hand_over(&request) {
        return Ok(());
    }
    desktop::open_with::install();
    desktop::open_with::queue_launch_actions(&request);
    let paths = request.paths;
    let viewport = eframe::egui::ViewportBuilder::default();
    #[cfg(target_os = "macos")]
    let viewport = viewport
        .with_fullsize_content_view(true)
        .with_title_shown(false)
        .with_titlebar_shown(false);
    let options = eframe::NativeOptions {
        #[cfg(windows)]
        wgpu_options: desktop::windows_graphics(),
        viewport: viewport
            .with_title("Ashina")
            .with_inner_size([1200.0, 820.0])
            .with_min_inner_size([720.0, 480.0])
            .with_icon(eframe::egui::IconData {
                rgba: desktop::icon::rgba(128),
                width: 128,
                height: 128,
            })
            .with_drag_and_drop(true),
        ..Default::default()
    };
    let create: eframe::AppCreator<'_> =
        Box::new(move |cc| Ok(Box::new(desktop::Viewer::new(cc, paths))));
    #[cfg(windows)]
    return desktop::run_windows_graphics(options, create);
    #[cfg(not(windows))]
    eframe::run_native("Ashina", options, create)
}

#[test]
fn gui_failures_expose_only_fixed_messages() {
    use eframe::egui_wgpu::WgpuError;

    assert_eq!(run_gui(|| Ok(())), Ok(()));
    assert_eq!(
        run_gui(|| Err(WgpuError::CustomNativeAdapterSelectionError("private".into()).into())),
        Err("Ashina encountered a graphics error")
    );
    assert_eq!(
        run_gui(|| Err(eframe::Error::AppCreation("private.pdf".into()))),
        Err("Ashina couldn’t start")
    );
    assert_eq!(
        run_gui(|| panic!("private.pdf")),
        Err("Ashina stopped unexpectedly")
    );
}
