//! The Parallels DX12 driver can lack the binding tier required by wgpu.
//! Its native OpenGL driver can still present through Metal.
use std::path::Path;

#[cfg(windows)]
use eframe::{AppCreator, NativeOptions, Renderer, egui_wgpu::WgpuConfiguration};
#[cfg(windows)]
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

#[cfg(windows)]
pub(crate) fn windows_graphics() -> WgpuConfiguration {
    // Limit the frame backlog without disabling vsync.
    WgpuConfiguration {
        desired_maximum_frame_latency: Some(1),
        ..Default::default()
    }
}

#[cfg(windows)]
pub(crate) fn windows_software_graphics() -> WgpuConfiguration {
    let mut config = windows_graphics();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup {
        setup.instance_descriptor.backends = wgpu::Backends::DX12;
        setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, surface| {
            adapters
                .iter()
                .find(|a| {
                    a.get_info().device_type == wgpu::DeviceType::Cpu
                        && surface.is_none_or(|s| a.is_surface_supported(s))
                })
                .cloned()
                .ok_or_else(|| "No compatible Windows software renderer".into())
        }));
    }
    config
}

fn supported_renderer(name: &str) -> bool {
    name == "Parallels using Metal" || name.starts_with("Parallels using Metal (")
}

#[cfg(windows)]
pub(crate) fn validate_parallels_gl(cc: &eframe::CreationContext<'_>) -> Result<(), &'static str> {
    use eframe::glow::{self, HasContext};
    let gl = cc.gl.as_ref().ok_or("Missing OpenGL context")?;
    // SAFETY: eframe invokes the creator with the new context current on this thread.
    let name = unsafe { gl.get_parameter_string(glow::RENDERER) };
    let v = gl.version();
    if !supported_renderer(&name) || v.is_embedded || (v.major, v.minor) < (3, 3) {
        return Err("Unsupported Parallels OpenGL driver");
    }
    Ok(())
}

// An exception in a native driver can terminate the process without unwinding.
// Leave an interrupted run a software-only launch, independent of PDF recovery.
// A clean exit (including a clean software session) re-arms the next attempt.
fn guarded_session<E>(directory: &Path, run: impl FnOnce(bool) -> Result<(), E>) -> Result<(), E> {
    let marker = directory.join("parallels-gl.running");
    let armed = std::fs::create_dir_all(directory).and_then(|_| std::fs::File::create_new(&marker));
    let cleanup = armed.is_ok()
        || armed
            .as_ref()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists);
    let accelerate = armed.is_ok();
    drop(armed);
    run(accelerate)?;
    if cleanup {
        let _ = std::fs::remove_file(marker);
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn run_windows_graphics(
    options: NativeOptions,
    create: AppCreator<'_>,
) -> eframe::Result {
    if std::env::var_os("ASHINA_FORCE_SOFTWARE").as_deref() == Some("1".as_ref()) {
        return software(options, create);
    }
    if !super::parallels::is_parallels_display() {
        return eframe::run_native("Ashina", options, create);
    }
    guarded_session(&mypdf_milestone0::assets::data_directory(), |accelerate| {
        if accelerate {
            try_accelerated(options, create, validate_parallels_gl)
        } else {
            software(options, create)
        }
    })
}

#[cfg(windows)]
fn software(mut options: NativeOptions, create: AppCreator<'_>) -> eframe::Result {
    options.renderer = Renderer::Wgpu;
    options.wgpu_options = windows_software_graphics();
    eframe::run_native("Ashina", options, create)
}

#[cfg(windows)]
fn try_accelerated(
    options: NativeOptions,
    create: AppCreator<'_>,
    validate: impl FnOnce(&eframe::CreationContext<'_>) -> Result<(), &'static str>,
) -> eframe::Result {
    let mut create = Some(create);
    // Windows eframe reuses the event loop with run_and_return. Keep the single
    // instance mailbox and launch arguments, and never create two viewers.
    let attempt = catch_unwind(AssertUnwindSafe(|| {
        let accelerated = NativeOptions {
            renderer: Renderer::Glow,
            hardware_acceleration: eframe::HardwareAcceleration::Required,
            run_and_return: true,
            ..options.clone()
        };
        eframe::run_native(
            "Ashina",
            accelerated,
            Box::new(|cc| {
                validate(cc)?;
                create.take().expect("single-use app creator")(cc)
            }),
        )
    }));
    match (attempt, create) {
        (
            Ok(Err(
                eframe::Error::Glutin(_)
                | eframe::Error::NoGlutinConfigs(..)
                | eframe::Error::OpenGL(_)
                | eframe::Error::AppCreation(_),
            ))
            | Err(_),
            Some(unused),
        ) => {
            eprintln!(
                "Ashina could not initialize accelerated graphics. Using software rendering."
            );
            software(options, unused)
        }
        (Ok(result), _) => result,
        (Err(payload), _) => resume_unwind(payload),
    }
}

#[cfg(all(windows, test))]
#[allow(dead_code)]
pub(crate) fn test_rejected_glow(options: NativeOptions, create: AppCreator<'_>) -> eframe::Result {
    let mut rejected = false;
    try_accelerated(options, create, |cc| {
        validate_parallels_gl(cc)?;
        rejected = true;
        println!("rejected_valid_glow=true");
        Err("Deliberate graphics failure in isolated benchmark")
    })?;
    assert!(rejected, "no valid Parallels context reached the test");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_parallels_metal() {
        assert!(supported_renderer("Parallels using Metal (Apple M5 Pro)"));
        for name in [
            "",
            "GDI Generic",
            "llvmpipe",
            "Parallels using Metal emulated",
        ] {
            assert!(!supported_renderer(name));
        }
    }

    #[test]
    fn interrupted_session_recovers_with_software_then_retries_acceleration() {
        let dir = tempfile::tempdir().unwrap();
        let mut calls = vec![];
        for result in [Err(()), Ok(()), Ok(())] {
            let actual = guarded_session(dir.path(), |gl| {
                calls.push(gl);
                result
            });
            assert_eq!(actual, result);
        }
        assert_eq!(calls, [true, false, true]);
    }

    #[test]
    fn cannot_arm_guard_means_software() {
        let file = tempfile::NamedTempFile::new().unwrap();
        guarded_session(file.path(), |gl| {
            assert!(!gl);
            Ok::<_, ()>(())
        })
        .unwrap();
    }
}
