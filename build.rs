#![forbid(unsafe_code)]

#[path = "tools/origins/src/compare.rs"]
mod compare;

fn stage(source: &std::path::Path, destination: &std::path::Path) -> std::io::Result<()> {
    println!("cargo:rerun-if-changed={}", destination.display());
    if compare::matches_file(source, destination)? {
        return Ok(());
    }
    std::fs::create_dir_all(destination.parent().unwrap())?;
    // Replace the directory entry without truncating another hard-linked export.
    let temp = destination.with_added_extension(format!("{}.tmp", std::process::id()));
    let mut input = std::fs::File::open(source)?;
    let mut output = std::fs::File::create_new(&temp)?;
    let copied = std::io::copy(&mut input, &mut output);
    drop(output);
    if let Err(error) = copied.and_then(|_| std::fs::rename(&temp, destination)) {
        let _ = std::fs::remove_file(temp);
        return Err(error);
    }
    Ok(())
}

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
        let copy = |source: std::path::PathBuf, destination: std::path::PathBuf| {
            println!("cargo:rerun-if-changed={}", source.display());
            stage(&source, &destination)
                .unwrap_or_else(|error| panic!("Stage {}: {error}", destination.display()));
        };
        let target = checkout.join("target/assets");
        for name in [
            "game.json",
            "cinematics.json",
            "enemies.json",
            "weapons.json",
            "audio.json",
            "fx_catalog.json",
        ] {
            copy(
                checkout.join("gameplay/origins").join(name),
                target.join(name),
            );
        }
        for (folder, destination) in [("origins", "ui"), ("multiplayer", "multiplayer/ui")] {
            let ui = checkout.join("gameplay").join(folder).join("ui");
            println!("cargo:rerun-if-changed={}", ui.display());
            for entry in std::fs::read_dir(ui).expect("read SVG directory") {
                let entry = entry.expect("read SVG entry");
                if entry.path().extension().is_some_and(|ext| ext == "svg") {
                    copy(
                        entry.path(),
                        target.join(destination).join(entry.file_name()),
                    );
                }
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
            for directory in [profile_dir.to_path_buf(), profile_dir.join("deps")] {
                let destination = directory.join(name);
                stage(&dll, &destination)
                    .unwrap_or_else(|error| panic!("Stage {}: {error}", destination.display()));
            }
        }
        println!("cargo:rustc-link-arg-bin=origins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=origins=/MANIFESTUAC:level='asInvoker' uiAccess='false'"
        );
    }
}

#[test]
fn staging_replaces_only_the_export_entry() {
    let dir = std::env::temp_dir().join(format!("origins-stage-{}", std::process::id()));
    let source = dir.join("menu.svg");
    let destination = dir.join("ui/menu.svg");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&source, "frame").unwrap();
    stage(&source, &destination).unwrap();
    let linked = dir.join("other-export.svg");
    std::fs::hard_link(&destination, &linked).unwrap();
    std::fs::write(&source, "panel").unwrap();
    stage(&source, &destination).unwrap();
    assert_eq!(std::fs::read_to_string(destination).unwrap(), "panel");
    assert_eq!(std::fs::read_to_string(linked).unwrap(), "frame");
    std::fs::remove_dir_all(dir).unwrap();
}
