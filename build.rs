#![forbid(unsafe_code)]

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
    if std::env::var_os("CARGO_FEATURE_GAME").is_some() {
        let checkout = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
        let ui = checkout.join("gameplay/origins/ui");
        println!("cargo:rerun-if-changed={}", ui.display());
        let artwork = std::fs::read_dir(ui)
            .expect("read SVG directory")
            .map(|entry| {
                std::path::Path::new("ui").join(entry.expect("read SVG entry").file_name())
            })
            .filter(|path| path.extension().is_some_and(|ext| ext == "svg"));
        for name in [
            "game.json",
            "cinematics.json",
            "enemies.json",
            "weapons.json",
            "audio.json",
            "fx_catalog.json",
        ]
        .into_iter()
        .map(std::path::PathBuf::from)
        .chain(artwork)
        {
            let source = checkout.join("gameplay/origins").join(&name);
            let destination = checkout.join("target/assets").join(name);
            println!("cargo:rerun-if-changed={}", source.display());
            println!("cargo:rerun-if-changed={}", destination.display());
            let bytes = std::fs::read(&source).expect("read authored Origins asset");
            if std::fs::read(&destination).ok().as_deref() != Some(bytes.as_slice()) {
                std::fs::create_dir_all(destination.parent().unwrap())
                    .expect("create runtime asset root");
                std::fs::write(&destination, bytes).expect("stage Origins asset");
            }
        }
    }

    if std::env::var_os("CARGO_FEATURE_GAME").is_some()
        && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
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
            println!("cargo:rerun-if-changed={}", dll.display());
            let bytes = std::fs::read(&dll)
                .unwrap_or_else(|error| panic!("Read {}: {error}", dll.display()));
            for directory in [profile_dir.to_path_buf(), profile_dir.join("deps")] {
                let destination = directory.join(name);
                if std::fs::read(&destination).ok().as_deref() != Some(bytes.as_slice()) {
                    std::fs::write(&destination, &bytes)
                        .unwrap_or_else(|error| panic!("Stage {}: {error}", destination.display()));
                }
            }
        }
        println!("cargo:rustc-link-arg-bin=origins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=origins=/MANIFESTUAC:level='asInvoker' uiAccess='false'"
        );
    }
}
