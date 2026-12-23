//! Opt-in timing for the same synthetic file used in external readers.
//! Only measure parsing and rasterization. No file I/O, graphics window or IPC.
#[path = "support/load_pdf.rs"]
mod load_pdf;

use mypdf_milestone0::{file_save, viewer::PageRenderer};
use std::{path::PathBuf, time::Instant};

#[test]
#[ignore = "Run optimized with ASHINA_READER_OUTPUT set to a new directory"]
fn shared_reader_workload() -> anyhow::Result<()> {
    let dir = PathBuf::from(std::env::var_os("ASHINA_READER_OUTPUT").expect("output directory"));
    std::fs::create_dir_all(&dir)?;
    let bytes = load_pdf::report(120, 1024);
    file_save::write_new(&dir.join("Ashina-120-pages.pdf"), &bytes)?;
    // The first pass warms up fonts and the renderer. Each pass reopens
    // the document and renders every page at 144 dpi, in order.
    for pass in 0..8 {
        let start = Instant::now();
        let source = PageRenderer::new(&bytes)?;
        let mut renderer = source.batch();
        let mut first = 0;
        for page in 0..120 {
            let (dimensions, pixels) = renderer.render(page, 2.)?;
            assert_eq!(dimensions, [800, 1000]);
            assert_eq!(pixels.len(), 800 * 1000 * 4);
            if page == 0 {
                first = start.elapsed().as_micros();
            }
            // A blank page is artificially fast. Sample inside the scan.
            assert!(
                (120..680)
                    .step_by(16)
                    .any(|x| pixels[(720 * 800 + x) * 4] < 180)
            );
        }
        println!(
            "pass={pass} first_us={first} all_us={}",
            start.elapsed().as_micros()
        );
    }
    Ok(())
}
