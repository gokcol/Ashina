//! Opt-in, windowed desktop latency probe. No code in the shipping application.
//! Run with cargo bench --bench desktop_frames -- --scripted (or --manual).
//! Add --menus to exercise Read mode's context menu before the usual workload.
//! Windows defaults to Wgpu for comparisons. Use --auto-renderer for Ashina's
//! renderer selection, --force-software to measure the fallback, or
//! --glow-no-vsync to diagnose swap waits on a validated Parallels context.
//! --scripted --reject-glow tests a failed GL startup followed by CPU retry.
//! --scripted --capture saves the generated document as synthetic.png in the
//! working directory. Run captures separately from timing runs. Never log input.
use eframe::{egui, egui_wgpu};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// Compile the same private desktop code as the test suite, without its native
// file associations, Jump Lists, recent documents or automatic updater.
#[allow(dead_code, unused_imports)]
mod desktop {
    #[cfg(any(target_os = "macos", windows))]
    pub(super) mod memory_probe {
        include!("desktop_frames/memory.rs");
    }

    fn test_window(cc: &eframe::CreationContext<'_>) -> Viewer {
        let app = Viewer::new(cc, vec![]);
        #[cfg(target_os = "macos")]
        assert!(
            app.window_drag.is_none(),
            "the standard test title bar must remain draggable"
        );
        app
    }

    pub(super) fn fixture(cc: &eframe::CreationContext<'_>, full_backdrop: bool) -> Viewer {
        let mut app = test_window(cc);
        if full_backdrop {
            app.software_renderer = false;
        }
        println!("software_backdrop={}", app.software_renderer);
        for i in 0..8 {
            let source = content::edit_benchmark::load_pdf::report(120, 512);
            let source = mypdf_milestone0::text_layer::add(
                &source,
                1,
                "Added text",
                [50., 120., 240., 30.],
                16.,
                [0.; 3],
                &Default::default(),
                &[],
            )
            .unwrap();
            let path =
                mypdf_milestone0::assets::data_directory().join(format!("Benchmark-{i}.pdf"));
            mypdf_milestone0::file_save::write_new(&path, &source).unwrap();
            app.open(path, &cc.egui_ctx);
        }
        app.active = 0;
        app
    }

    pub(super) const MENU_OPENS: usize = 48;
    pub(super) const MENU_FRAMES: usize = MENU_OPENS * 3;

    // A real secondary press, release, then Escape. Verify that the expected
    // page's popup opened and closed, including after the last dismissal.
    fn menu_step(tab: &Tab, ctx: &egui::Context, n: usize, raw: &mut egui::RawInput) {
        let id = egui::Id::new((tab.id, 0usize, "contextual_page_menu"));
        assert_eq!(
            egui::Popup::is_id_open(ctx, id),
            n % 3 == 2,
            "menu frame {n}"
        );
        if n == MENU_FRAMES {
            return;
        }
        if n % 3 == 2 {
            for pressed in [true, false] {
                raw.events.push(egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Default::default(),
                });
            }
        } else {
            let (view, offset, _) = tab.document_view.unwrap();
            let page = tab.document_layout.as_ref().unwrap().rects[0]
                .translate(view.min.to_vec2() - offset);
            let pos = page.intersect(view).center();
            assert!(view.contains(pos) && page.contains(pos));
            raw.events.extend([
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed: n.is_multiple_of(3),
                    modifiers: Default::default(),
                },
            ]);
        }
    }

    // One action per native input frame. Check the effects, not just the event count.
    pub(super) fn step(
        app: &mut Viewer,
        ctx: &egui::Context,
        n: usize,
        menu_frames: usize,
        raw: &mut egui::RawInput,
    ) -> bool {
        use egui::{Event, Key, Modifiers};
        let tab = &app.tabs[app.active];
        if n == 0
            && (!app.tabs.iter().all(|t| t.index_done)
                || tab.rasters.is_empty()
                || tab.document_view.is_none())
        {
            return false;
        }
        if menu_frames > 0 && n <= menu_frames {
            menu_step(tab, ctx, n, raw);
            if n < menu_frames {
                return true;
            }
        }
        let n = n - menu_frames;
        let key = |key, modifiers, pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        if n < 64 {
            let center = tab.document_view.unwrap().0.center();
            raw.events.extend([
                Event::PointerMoved(center),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -6.),
                    modifiers: Default::default(),
                },
            ]);
            return true;
        }
        let n = n - 64;
        if n == 0 {
            assert!(tab.document_view.unwrap().1.y > 0.);
        }
        let text_point = || {
            let (view, offset, _) = tab.document_view.unwrap();
            let point = view.min - offset
                + tab.document_layout.as_ref().unwrap().rects[0].min.to_vec2()
                + vec2(105., 132.) * tab.scale;
            assert!(view.contains(point));
            point
        };
        let pointer = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        match n {
            0..=71 => {
                assert_eq!(app.active, n % 8);
                raw.modifiers = Modifiers::CTRL;
                raw.events.extend([
                    key(Key::Tab, raw.modifiers, true),
                    key(Key::Tab, raw.modifiers, false),
                ]);
            }
            72 => {
                assert_eq!(app.active, 0);
                app.editor.mode = editing::Mode::Edit;
                app.tabs[0].set_zoom(Zoom::Scale(1.));
                app.tabs[0].jump(0);
            }
            73..=81 => (),
            82..=83 => {
                if app.content.inspection.is_none() {
                    return false;
                }
                let point = text_point();
                raw.events
                    .extend([Event::PointerMoved(point), pointer(point, n == 82)]);
            }
            84..=147 => {
                let value = app.content.existing_text().expect("no inline editor");
                assert_eq!(value.len(), "Added text".len() + n % 2);
                if n.is_multiple_of(2) {
                    raw.events.push(Event::Text("x".into()));
                } else {
                    raw.events.extend([
                        key(Key::Backspace, Modifiers::NONE, true),
                        key(Key::Backspace, Modifiers::NONE, false),
                    ]);
                }
            }
            148 => {
                assert_eq!(app.content.existing_text(), Some("Added text"));
                raw.events.push(pointer(text_point(), true));
            }
            149..=212 => raw.events.push(Event::PointerMoved(
                text_point() + vec2((n - 139) as f32, 25.),
            )),
            213 => raw
                .events
                .push(pointer(text_point() + vec2(73., 25.), false)),
            214 => assert!(
                app.content.has_pending_text_change(tab.id),
                "drag did not change placement"
            ),
            _ => (),
        }
        true
    }
    include!("../src/desktop/mod.rs");
}

#[derive(Clone)]
struct Sample {
    kind: &'static str,
    start: Instant,
    ui_us: u64,
    gap_us: Option<u64>,
    results: Results,
}
type Results = Arc<Mutex<Vec<(&'static str, u64, Option<u64>, Option<u64>)>>>;
impl Sample {
    fn record(&self, gpu_us: Option<u64>) {
        self.results
            .lock()
            .unwrap()
            .push((self.kind, self.ui_us, gpu_us, self.gap_us));
    }
}

impl egui_wgpu::CallbackTrait for Sample {
    fn prepare(
        &self,
        _: &wgpu::Device,
        _: &wgpu::Queue,
        _: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        _: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let sample = self.clone();
        encoder.on_submitted_work_done(move || {
            let gpu_us = sample.start.elapsed().as_micros() as u64;
            sample.record(Some(gpu_us));
        });
        vec![]
    }
    fn paint(
        &self,
        _: egui::PaintCallbackInfo,
        _: &mut wgpu::RenderPass<'static>,
        _: &egui_wgpu::CallbackResources,
    ) {
    }
}

fn action(raw: &egui::RawInput, dragging: bool) -> Option<&'static str> {
    use egui::{Event, Key};
    let dragging = dragging
        && !raw
            .events
            .iter()
            .any(|e| matches!(e, Event::PointerButton { .. }));
    raw.events.iter().find_map(|event| match event {
        Event::Text(_)
        | Event::Key {
            key: Key::Backspace,
            pressed: true,
            ..
        } => Some("typing"),
        Event::Key {
            key: Key::Tab,
            modifiers,
            pressed: true,
            ..
        } if modifiers.ctrl => Some("tabs"),
        Event::MouseWheel { .. } | Event::Zoom(_) => Some("scroll"),
        Event::PointerButton {
            button: egui::PointerButton::Secondary,
            pressed: false,
            ..
        } => Some("menu"),
        Event::PointerMoved(_) if dragging => Some("drag"),
        _ => None,
    })
}

type Capture = Arc<std::sync::OnceLock<Arc<egui::ColorImage>>>;

struct Probe {
    app: desktop::Viewer,
    manual: bool,
    menu_frames: usize,
    frame: usize,
    start: Instant,
    current: Option<Sample>,
    previous: Option<(&'static str, Instant)>,
    results: Results,
    expected: usize,
    capture: Option<Capture>,
}
impl eframe::App for Probe {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.app.clear_color(visuals)
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let now = Instant::now();
        if !self.manual {
            if let Some(capture) = &self.capture {
                for event in &raw.events {
                    if let egui::Event::Screenshot { image, .. } = event {
                        let _ = capture.set(image.clone());
                    }
                }
            }
            raw.events.clear();
            raw.dropped_files.clear();
            raw.hovered_files.clear();
            raw.modifiers = Default::default();
            if desktop::step(&mut self.app, ctx, self.frame, self.menu_frames, raw) {
                self.frame += 1;
            }
        }
        self.app.raw_input_hook(ctx, raw);
        self.current = action(raw, ctx.input(|i| i.pointer.primary_down())).map(|kind| {
            let gap_us = self
                .previous
                // Menu openings are separated by two deliberate input frames.
                .filter(|(k, _)| *k == kind && !self.manual && kind != "menu")
                .map(|(_, t)| now.duration_since(t).as_micros() as u64);
            self.previous = Some((kind, now));
            self.expected += 1;
            Sample {
                kind,
                start: now,
                ui_us: 0,
                gap_us,
                results: self.results.clone(),
            }
        });
    }
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if (!self.manual
            && self.frame > 279 + self.menu_frames
            && self.capture.as_ref().is_none_or(|c| c.get().is_some())
            && self.results.lock().unwrap().len() == self.expected)
            || self.start.elapsed() >= Duration::from_secs(45)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        self.app.update(ctx, frame);
        // One raw input may take several layout passes. Time through the final
        // pass, and submit at most one sample and screenshot per input.
        if ctx.will_discard() {
            return;
        }
        if self.capture.is_some() && self.frame == self.menu_frames + 197 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        if let Some(mut sample) = self.current.take() {
            sample.ui_us = sample.start.elapsed().as_micros() as u64;
            if frame.wgpu_render_state().is_some() {
                ctx.debug_painter()
                    .add(egui_wgpu::Callback::new_paint_callback(
                        ctx.content_rect(),
                        sample,
                    ));
            } else {
                // Glow has no equivalent GPU completion callback.
                sample.record(None);
            }
        }
        if self.manual {
            ctx.request_repaint_after(Duration::from_secs(1));
        } else {
            ctx.request_repaint();
        }
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let manual = args.iter().any(|x| x == "--manual");
    let memory = args.iter().any(|x| x == "--memory");
    let menus = !manual && args.iter().any(|x| x == "--menus");
    let scripted = args.iter().any(|x| x == "--scripted");
    let capture = args.iter().any(|x| x == "--capture");
    let reject = args.iter().any(|x| x == "--reject-glow");
    anyhow::ensure!(
        !(capture || reject) || (scripted && !manual && !memory),
        "--capture and --reject-glow require a scripted frame run"
    );
    if !manual && !memory && !scripted {
        return Ok(());
    }
    #[cfg(not(test))]
    anyhow::bail!("use cargo bench");
    let automatic = args.iter().any(|x| x == "--auto-renderer");
    let software = args.iter().any(|x| x == "--force-software");
    let unsynced = args.iter().any(|x| x == "--glow-no-vsync");
    let overrides = [automatic, software, unsynced, reject]
        .into_iter()
        .filter(|v| *v)
        .count();
    anyhow::ensure!(
        overrides <= 1,
        "choose one of --auto-renderer, --force-software, --glow-no-vsync or --reject-glow"
    );
    anyhow::ensure!(
        overrides == 0 || (cfg!(windows) && !memory),
        "renderer selection requires a Windows frame run"
    );
    anyhow::ensure!(
        overrides == 0 || !args.iter().any(|arg| arg == "--default-queue"),
        "--default-queue applies to the Wgpu baseline only"
    );
    if !args.iter().any(|x| x == "--isolated") {
        let dir = tempfile::tempdir()?;
        let status = std::process::Command::new(std::env::current_exe()?)
            .args(&args[1..])
            .arg("--isolated")
            .env("MYPDF_DATA_DIR", dir.path())
            .status()?;
        anyhow::ensure!(status.success(), "benchmark failed: {status}");
        return Ok(());
    }
    let results = Results::default();
    let sink = results.clone();
    let capture = capture.then(Capture::default);
    let screenshot = capture.clone();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default().with_inner_size([1200., 820.]),
        #[cfg(all(test, windows))]
        wgpu_options: if software {
            desktop::windows_software_graphics()
        } else if args.iter().any(|arg| arg == "--default-queue") {
            Default::default()
        } else {
            desktop::windows_graphics()
        },
        ..Default::default()
    };
    if memory {
        #[cfg(any(target_os = "macos", windows))]
        return desktop::memory_probe::run(options);
        #[cfg(not(any(target_os = "macos", windows)))]
        anyhow::bail!("The native memory probe requires macOS or Windows");
    }
    let full_backdrop = args.iter().any(|arg| arg == "--full-backdrop");
    let title = if manual {
        "Ashina frame test"
    } else {
        "Ashina · Automated frame test"
    };
    let run = |mut options: eframe::NativeOptions, creator: eframe::AppCreator<'_>| {
        options.viewport = options.viewport.with_title(title);
        #[cfg(all(test, windows))]
        if reject {
            return desktop::test_rejected_glow(options, creator);
        }
        #[cfg(windows)]
        if automatic {
            return desktop::run_windows_graphics(options, creator);
        } else if unsynced {
            options.renderer = eframe::Renderer::Glow;
            options.hardware_acceleration = eframe::HardwareAcceleration::Required;
            options.vsync = false;
        }
        eframe::run_native(title, options, creator)
    };
    let arch = std::env::consts::ARCH;
    let queue = options.wgpu_options.desired_maximum_frame_latency;
    // Automatic mode can retry with Wgpu. Report whichever context survived.
    let mut used_wgpu = false;
    let (stop, rx) = std::sync::mpsc::channel::<()>();
    run(
        options,
        Box::new(|cc| {
            if let Some(state) = &cc.wgpu_render_state {
                used_wgpu = true;
                println!("arch={arch} requested_queue={queue:?}");
                let info = state.adapter.get_info();
                let cpu = info.device_type == wgpu::DeviceType::Cpu;
                println!(
                    "backend={:?} device_type={:?}",
                    info.backend, info.device_type
                );
                println!(
                    "adapter_id={:04x}:{:04x} adapter_name={:?} adapter_driver={:?} cpu={cpu}",
                    info.vendor, info.device, info.name, info.driver
                );
                if (software || reject) && !cpu {
                    return Err("software run did not select a CPU adapter".into());
                }
                let device = state.device.clone();
                // Without polling, a completion may not be dispatched until the next input.
                std::thread::spawn(move || {
                    while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                        rx.recv_timeout(Duration::from_millis(1))
                    {
                        let _ = device.poll(wgpu::PollType::Poll);
                    }
                });
            }
            #[cfg(windows)]
            if let Some(gl) = &cc.gl {
                use eframe::glow::{self, HasContext};
                if reject {
                    return Err("rejected context was passed to the viewer".into());
                }
                let sync = if unsynced { "GL-no-vsync" } else { "GL-vsync" };
                println!("arch={arch} requested_queue={sync}");
                // SAFETY: eframe makes this context current on the creation thread.
                unsafe {
                    println!(
                        "backend=Glow renderer={:?} vendor={:?} version={:?}",
                        gl.get_parameter_string(glow::RENDERER),
                        gl.get_parameter_string(glow::VENDOR),
                        gl.get_parameter_string(glow::VERSION)
                    );
                }
            }
            #[cfg(all(test, windows))]
            if unsynced {
                desktop::validate_parallels_gl(cc)?;
            }
            Ok(Box::new(Probe {
                capture,
                app: desktop::fixture(cc, full_backdrop),
                manual,
                menu_frames: if menus { desktop::MENU_FRAMES } else { 0 },
                frame: 0,
                start: Instant::now(),
                current: None,
                previous: None,
                results: sink,
                expected: 0,
            }))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    drop(stop);
    if let Some(screenshot) = screenshot {
        use image::ImageEncoder;
        let image = screenshot
            .get()
            .ok_or_else(|| anyhow::anyhow!("no synthetic screenshot received"))?;
        let file = std::fs::File::create_new("synthetic.png")?;
        image::codecs::png::PngEncoder::new(file).write_image(
            image.as_raw(),
            image.width() as u32,
            image.height() as u32,
            image::ExtendedColorType::Rgba8,
        )?;
        println!("capture={}x{}", image.width(), image.height());
    }
    let mut metrics = BTreeMap::<_, Vec<u64>>::new();
    for &(kind, ui, gpu, gap) in results.lock().unwrap().iter() {
        for (key, value) in [("ui", Some(ui)), ("gpu_done", gpu), ("interval", gap)] {
            if let Some(value) = value {
                metrics
                    .entry(format!("{kind}_{key}_us"))
                    .or_default()
                    .push(value);
            }
        }
    }
    if !manual {
        let series = [("scroll", 64), ("tabs", 72), ("typing", 64), ("drag", 64)];
        for (name, n) in series
            .into_iter()
            .chain(menus.then_some(("menu", desktop::MENU_OPENS)))
        {
            for (stage, expected) in [
                ("ui", n),
                ("gpu_done", if used_wgpu { n } else { 0 }),
                ("interval", if name == "menu" { 0 } else { n - 1 }),
            ] {
                let key = format!("{name}_{stage}_us");
                let received = metrics.get(&key).map_or(0, Vec::len);
                anyhow::ensure!(
                    received == expected,
                    "incomplete series: {key}, received {received}, expected {expected}"
                );
            }
        }
    }
    anyhow::ensure!(!metrics.is_empty(), "no input recorded");
    for (key, mut values) in metrics {
        values.sort_unstable();
        let n = values.len();
        println!(
            "{key} n={n} p50={} p95={} p99={} max={} over_60hz_budget={} over_50ms={}",
            values[(n - 1) / 2],
            values[(95 * n).div_ceil(100) - 1],
            values[(99 * n).div_ceil(100) - 1],
            values[n - 1],
            values.iter().filter(|&&v| v > 16_666).count(),
            values.iter().filter(|&&v| v > 50_000).count()
        );
    }
    Ok(())
}
