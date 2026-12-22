// Windowed process measurements, separate from the latency workload. Use a
// private profile, synthetic documents and the same screen/scale on both runs.
use super::*;
use std::time::{Duration, Instant};

// 12 reports with a 1.9 MiB scan, three with an 11.4 MiB scan. Each
// document reuses its scan on all pages and has a searchable text layer.
fn report(index: usize) -> Vec<u8> {
    use lopdf::{Document, Object, Stream, dictionary};
    let large = index % 5 == 4;
    let side = if large { 3456u32 } else { 1408u32 };
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let font =
        doc.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
    let image = doc.add_object(Stream::new(
        dictionary! {
            "Type"=>"XObject","Subtype"=>"Image","ColorSpace"=>"DeviceGray",
            "Width"=>side,"Height"=>side,"BitsPerComponent"=>8
        },
        (0..side * side).map(|i| (i ^ (i >> 8)) as u8).collect(),
    ));
    let resources = doc.add_object(dictionary! {
        "Font"=>dictionary!{"F1"=>font}, "XObject"=>dictionary!{"Scan"=>image}
    });
    let mut kids = vec![];
    for n in 1..=40 {
        let mut contents = format!(
            "q 410 0 0 260 45 32 cm /Scan Do Q\nBT /F1 11 Tf 45 785 Td 16 TL (Report {index} page {n}) Tj T*\n"
        );
        contents.push_str(
            &"(A line of text for search, selection and indexing in a synthetic report.) Tj T*\n"
                .repeat(28),
        );
        contents.push_str("ET");
        let stream = doc.add_object(Stream::new(dictionary! {}, contents.into_bytes()));
        let page = doc.add_object(dictionary! {
            "Type"=>"Page", "Parent"=>pages, "Resources"=>resources,
            "MediaBox"=> vec![0.into(),0.into(),595.into(),842.into()], "Contents"=>stream
        });
        kids.push(Object::Reference(page));
    }
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type"=>"Pages","Kids"=>kids,"Count"=>40
        }),
    );
    let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    doc.trailer.set("Root", root);
    let mut pdf = vec![];
    doc.save_to(&mut pdf).unwrap();
    assert_eq!(pdf.len() > 10 * 1024 * 1024, large);
    pdf
}

enum Phase {
    Home,
    Visit(usize),
    Idle,
    Return,
    Closed,
}

struct Window {
    app: Viewer,
    phase: Phase,
    since: Instant,
    start: Instant,
    high: u64,
    done: Arc<std::sync::atomic::AtomicBool>,
}

impl Window {
    fn enter(&mut self, phase: Phase) {
        self.phase = phase;
        self.since = Instant::now();
    }

    fn full_page(&self, ctx: &egui::Context) -> bool {
        let tab = &self.app.tabs[self.app.active];
        let Some(size) = tab.pages.first() else {
            return false;
        };
        tab.index_done
            && tab.pending.is_empty()
            && tab.document_view.is_some()
            && tab.rasters.contains_key(&viewer::raster_key(
                0,
                *size,
                tab.scale * ctx.pixels_per_point(),
                false,
            ))
    }
}

impl eframe::App for Window {
    fn raw_input_hook(&mut self, _: &egui::Context, raw: &mut egui::RawInput) {
        raw.events.clear();
        raw.modifiers = Default::default();
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.done.load(std::sync::atomic::Ordering::Acquire) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        assert!(
            self.start.elapsed() < Duration::from_secs(90),
            "incomplete memory workload"
        );
        self.app.update(ctx, frame);
        // Sample the same total as Performance, skipping the Mac heap and
        // graphics breakdown in this per-frame probe.
        #[cfg(target_os = "macos")]
        let total = memory::process::footprint();
        #[cfg(windows)]
        let total = memory::process::read(None).total;
        let bytes = total.expect("process memory unavailable");
        self.high = self.high.max(bytes);
        let elapsed = self.since.elapsed();
        let mut wait = Duration::from_millis(10);
        match self.phase {
            Phase::Home if elapsed.as_secs() >= 12 => {
                println!("home_bytes={bytes} scale={}", ctx.pixels_per_point());
                self.app
                    .open_memory("Synthetic-0.pdf".into(), report(0), ctx);
                self.enter(Phase::Visit(0));
            }
            Phase::Visit(i) if elapsed.as_millis() >= 400 && self.full_page(ctx) => {
                if i == 2 {
                    println!("three_bytes={bytes}");
                }
                if i < 14 {
                    self.app.open_memory(
                        format!("Synthetic-{}.pdf", i + 1).into(),
                        report(i + 1),
                        ctx,
                    );
                    self.enter(Phase::Visit(i + 1));
                } else {
                    assert!(self.app.tabs.iter().all(|t| t.indexed == 40));
                    println!("loaded_bytes={bytes}");
                    self.enter(Phase::Idle);
                }
            }
            Phase::Idle if elapsed.as_secs() >= 20 => {
                assert!(self.full_page(ctx));
                assert_eq!(self.app.tabs.len(), 15);
                println!(
                    "idle_bytes={bytes} raster_bytes={}",
                    self.app
                        .tabs
                        .iter_mut()
                        .map(Tab::raster_storage)
                        .sum::<usize>()
                );
                self.app.active = 13;
                wait = Duration::ZERO;
                self.enter(Phase::Return);
            }

            Phase::Return if self.full_page(ctx) => {
                println!("resume_us={}", elapsed.as_micros());
                for index in (0..15).rev() {
                    self.app.close(index);
                }
                self.enter(Phase::Closed);
            }
            Phase::Closed if elapsed.as_secs() >= 12 => {
                assert!(self.app.tabs.is_empty());
                println!("closed_bytes={bytes} sampled_high_bytes={}", self.high);
                self.done.store(true, std::sync::atomic::Ordering::Release);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            // Repainting throughout the quiet period keeps Metal buffers live.
            Phase::Idle => wait = Duration::from_secs(20).saturating_sub(elapsed),
            Phase::Home | Phase::Closed => wait = Duration::from_secs(12).saturating_sub(elapsed),
            _ => {}
        }
        ctx.request_repaint_after(wait);
    }
}

pub(crate) fn run(options: eframe::NativeOptions) -> anyhow::Result<()> {
    let completed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let done = completed.clone();
    eframe::run_native(
        "Ashina · Automated memory test",
        options,
        Box::new(move |cc| {
            let state = cc.wgpu_render_state.as_ref().unwrap();
            println!(
                "backend={:?} arch={}",
                state.adapter.get_info().backend,
                std::env::consts::ARCH
            );
            Ok(Box::new(Window {
                app: test_window(cc),
                phase: Phase::Home,
                start: Instant::now(),
                since: Instant::now(),
                high: 0,
                done,
            }))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    anyhow::ensure!(
        completed.load(std::sync::atomic::Ordering::Acquire),
        "incomplete native window test"
    );
    Ok(())
}
