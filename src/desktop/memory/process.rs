//! Process totals and independent readings. Heap and graphics allocations can
//! include both document data and app caches. Never add them to the estimates.
#[derive(Default)]
pub(in crate::desktop) struct Reading {
    pub total: Option<u64>,
    pub details: Option<[(&'static str, Option<u64>); 2]>,
}

#[cfg(target_os = "macos")]
pub(super) fn read(device: Option<&wgpu::Device>) -> Reading {
    let mut stats = std::mem::MaybeUninit::<libc::malloc_statistics_t>::zeroed();
    // SAFETY: a null zone asks macOS for aggregate statistics across all
    // malloc zones. The destination is a writable malloc_statistics_t.
    let heap = unsafe {
        libc::malloc_zone_statistics(std::ptr::null_mut(), stats.as_mut_ptr());
        stats.assume_init().size_in_use as u64
    };
    let graphics = device.and_then(|gpu| {
        // SAFETY: only read the existing Metal device's allocation counter.
        // Keep both guards alive and never mutate or destroy the device.
        let metal = unsafe { gpu.as_hal::<wgpu::hal::api::Metal>() }?;
        let raw = metal.raw_device().try_lock()?;
        Some(raw.current_allocated_size())
    });
    Reading {
        total: footprint(),
        details: Some([
            ("Live heap allocations", Some(heap)),
            ("Metal graphics", graphics),
        ]),
    }
}

#[cfg(windows)]
pub(in crate::desktop) fn read(_: Option<&wgpu::Device>) -> Reading {
    use windows_sys::Win32::System::{
        ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
        },
        Threading::GetCurrentProcess,
    };
    // Older versions of Windows may only fill the base counters.
    let mut info = PROCESS_MEMORY_COUNTERS_EX2::default();
    let extended = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    for size in [
        extended,
        std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
    ] {
        // SAFETY: EX2 has the base structure as its prefix and enough room
        // for either request. The handle refers to this process.
        let ok = unsafe {
            GetProcessMemoryInfo(
                GetCurrentProcess(),
                std::ptr::from_mut(&mut info).cast(),
                size,
            )
        };
        if ok != 0 {
            let total = info.WorkingSetSize as u64;
            let private = info.PrivateWorkingSetSize as u64;
            let details =
                (size == extended && info.cb >= extended && private <= total).then_some([
                    ("Private memory", Some(private)),
                    ("Shareable memory", total.checked_sub(private)),
                ]);
            return Reading {
                total: Some(total),
                details,
            };
        }
    }
    Reading::default()
}

#[cfg(not(any(target_os = "macos", windows)))]
pub(super) fn read(_: Option<&wgpu::Device>) -> Reading {
    Reading {
        total: footprint(),
        details: None,
    }
}

#[cfg(target_os = "macos")]
pub(in crate::desktop) fn footprint() -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::uninit();
    // SAFETY: the storage matches the requested version. Read only on success.
    unsafe {
        let result = libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V2,
            info.as_mut_ptr().cast(),
        );
        (result == 0).then(|| info.assume_init().ri_phys_footprint)
    }
}

#[cfg(target_os = "linux")]
fn footprint() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn footprint() -> Option<u64> {
    None
}

#[cfg(all(test, target_os = "macos"))]
pub(super) fn test_metal_device() -> Option<wgpu::Device> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let adapter = wgpu::Instance::default()
            .request_adapter(&Default::default())
            .await
            .ok()?;
        Some(adapter.request_device(&Default::default()).await.ok()?.0)
    })
}

#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "Requires a Metal device"]
fn performance_metal_reads_live_allocations() {
    let device = test_metal_device().expect("Metal unavailable");
    let before = read(Some(&device)).details.unwrap();
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 8 * 1024 * 1024,
        usage: wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let after = read(Some(&device)).details.unwrap();
    println!("{before:?} → {after:?}");
    assert!(after[0].1.unwrap() > 0);
    assert!(after[1].1.unwrap() >= before[1].1.unwrap() + buffer.size());
}
