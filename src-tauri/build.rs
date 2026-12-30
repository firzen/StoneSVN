fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/32x32.png");
    println!("cargo:rerun-if-changed=tauri.conf.json");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        for input in [
            "explorer/src",
            "explorer/Cargo.toml",
            "explorer/Cargo.lock",
            "tauri.windows.conf.json",
        ] {
            println!("cargo:rerun-if-changed={input}");
        }
        // Keep the extension independent of Tauri and build outside Cargo's locked target directory.
        let target = std::env::var("TARGET").unwrap();
        let status = std::process::Command::new(std::env::var_os("CARGO").unwrap())
            .args([
                "build",
                "--locked",
                "--release",
                "--manifest-path",
                "explorer/Cargo.toml",
                "--target-dir",
                "explorer/target",
                "--target",
                &target,
            ])
            .status()
            .expect("start Explorer extension build");
        assert!(status.success(), "Explorer extension build failed");
        std::fs::create_dir_all("target/explorer").unwrap();
        std::fs::copy(
            format!("explorer/target/{target}/release/stonesvn_explorer.dll"),
            "target/explorer/stonesvn_explorer.dll",
        )
        .unwrap();
        std::fs::copy(
            "target/explorer/stonesvn_explorer.dll",
            "target/explorer/stonesvn_overlay_v2.dll",
        )
        .unwrap();
    }
    tauri_build::build()
}
