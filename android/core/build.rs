fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    // The desktop crate's linker arguments do not propagate to the host
    // test harness. Match the desktop's weak links on SDKs that have them.
    let Ok(output) = std::process::Command::new("xcrun")
        .args(["--sdk", "macosx", "--show-sdk-path"])
        .output()
    else {
        return;
    };
    let sdk = String::from_utf8_lossy(&output.stdout);
    let frameworks = std::path::Path::new(sdk.trim()).join("System/Library/Frameworks");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    for name in ["Translation", "_Translation_SwiftUI"] {
        if frameworks.join(format!("{name}.framework")).is_dir() {
            println!("cargo:rustc-link-arg=-Wl,-weak_framework,{name}");
        }
    }
}
