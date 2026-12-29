#![forbid(unsafe_code)]

#[cfg(feature = "game")]
#[path = "tools/origins/src/staging.rs"]
mod staging;

#[cfg(feature = "game")]
fn stage(source: &std::path::Path, destination: &std::path::Path) {
    println!("cargo:rerun-if-changed={}", source.display());
    println!("cargo:rerun-if-changed={}", destination.display());
    staging::stage(source, destination)
        .unwrap_or_else(|error| panic!("Stage {}: {error}", destination.display()));
}

#[cfg(feature = "game")]
// Match the renderer's DLSS 310.9.1 SDK.
fn download_reconstruction(out: &std::path::Path) -> std::path::PathBuf {
    let dll = out.join("nvngx_dlssd.dll");
    let status = std::process::Command::new("powershell.exe")
        .env("ORIGINS_RR_PATH", &dll)
        .args(["-NoProfile", "-NonInteractive", "-Command", r#"
            $ErrorActionPreference = 'Stop'
            $path = $env:ORIGINS_RR_PATH
            $hash = '4BC7EA5FCB2F32CF86BC2CB072E8D2860914A0BE511CBDCB2FC206C1D9D83B80'
            if ((Test-Path -LiteralPath $path) -and (Get-FileHash -LiteralPath $path).Hash -eq $hash) { exit 0 }
            $url = 'https://raw.githubusercontent.com/NVIDIA/DLSS/374959484e79a640feaba44c93ac8cfb0a03f5b5/lib/Windows_x86_64/rel/nvngx_dlssd.dll'
            $tmp = "$path.partial"
            try {
                Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $tmp
                if ((Get-FileHash -LiteralPath $tmp).Hash -ne $hash) { throw 'DLSS RR checksum mismatch' }
                Move-Item -LiteralPath $tmp -Destination $path -Force
            } finally {
                if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp }
            }
        "#])
        .status().expect("Launch PowerShell to fetch NVIDIA Ray Reconstruction");
    assert!(
        status.success(),
        "Install nvngx_dlssd.dll in the DLSS SDK or allow the NVIDIA download"
    );
    dll
}

fn main() {
    // Only the in-workspace plugin manifest enables the Renzora host.
    println!("cargo:rustc-check-cfg=cfg(feature, values(\"renzora\"))");
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "game")]
    install();
}

#[cfg(feature = "game")]
fn install() {
    println!("cargo:rerun-if-changed=tools/origins/src/staging.rs");
    let checkout = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let target = checkout.join("target/assets");
    for name in [
        "game.json",
        "cinematics.json",
        "enemies.json",
        "weapons.json",
        "audio.json",
        "fx_catalog.json",
    ] {
        stage(
            &checkout.join("gameplay/origins").join(name),
            &target.join(name),
        );
    }
    for (folder, destination) in [("origins", "ui"), ("multiplayer", "multiplayer/ui")] {
        let ui = checkout.join("gameplay").join(folder).join("ui");
        println!("cargo:rerun-if-changed={}", ui.display());
        for entry in std::fs::read_dir(ui).expect("read SVG directory") {
            let entry = entry.expect("read SVG entry");
            if entry.path().extension().is_some_and(|ext| ext == "svg") {
                stage(
                    &entry.path(),
                    &target.join(destination).join(entry.file_name()),
                );
            }
        }
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        // NGX expects both DLLs beside the executable.
        let sdk = std::path::PathBuf::from(
            std::env::var_os("DLSS_SDK").expect("DLSS_SDK is required for the DLSS-enabled game"),
        );
        println!("cargo:rerun-if-env-changed=DLSS_SDK");
        let out_dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let profile_dir = out_dir.ancestors().nth(3).expect("Cargo profile directory");
        for name in ["nvngx_dlss.dll", "nvngx_dlssd.dll"] {
            let mut dll = sdk.join("lib/Windows_x86_64/rel").join(name);
            if name == "nvngx_dlssd.dll" && !dll.is_file() {
                dll = download_reconstruction(&out_dir);
            }
            for directory in [profile_dir.to_path_buf(), profile_dir.join("deps")] {
                stage(&dll, &directory.join(name));
            }
        }
        println!("cargo:rustc-link-arg-bin=origins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=origins=/MANIFESTUAC:level='asInvoker' uiAccess='false'"
        );
    }
}
