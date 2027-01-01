//! Offline checks for the game shaders. No game installation, graphics device or DLSS SDK required.
//! Run the full catalog with `cargo test --no-default-features --test shaders -- --include-ignored`.
use std::{fs, path::Path, process::Command};
use wesl::{
    CompileOptions, Resolver,
    resolver::{FileResolver, VirtualResolver},
    syntax::ModulePath,
};

fn validate(name: &str, code: &str) {
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    let module = naga::front::wgsl::parse_str(code)
        .unwrap_or_else(|e| panic!("{name}\n{}", e.emit_to_string(code)));
    assert!(!module.entry_points.is_empty(), "{name}");
    Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}\n{}", e.emit_to_string(code)));
}

fn compile(resolver: &impl Resolver, path: &ModulePath, flags: &[&str]) {
    let mut options = CompileOptions {
        imports: true,
        condcomp: true,
        visibility: false,
        ..Default::default()
    };
    for &flag in flags {
        options.features.flags.insert(flag.into(), true.into());
    }
    let name = format!("{path} {flags:?}");
    let code =
        wesl::compile(path, &options, resolver).unwrap_or_else(|error| panic!("{name}\n{error}"));
    validate(&name, &code.to_string());
}

const MATERIAL_VARIANTS: &[&[&str]] = &[
    &[],
    &["PROJECTORS"],
    &["TRACED_MATERIAL"],
    &["HYBRID"],
    &["HYBRID", "ANIMATED"],
];

#[test]
fn native_pipelines() {
    let resolver = FileResolver::new("src");
    for dir in [
        "src/rendering",
        "src/rendering/maps",
        "src/renzora/viewport",
    ] {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|ext| ext != "wesl") {
                continue;
            }
            let source = fs::read_to_string(&path).unwrap();
            if !["@vertex", "@fragment", "@compute"]
                .iter()
                .any(|stage| source.contains(stage))
            {
                continue;
            }
            let variants: &[&[&str]] = match path.file_stem().unwrap().to_str().unwrap() {
                "dlss_inputs" => &[&[], &["HYBRID"], &["RR"], &["HYBRID", "RR"]],
                "dlss_motion" => &[&[], &["RR"]],
                "depth_resolve" => &[&[], &["MULTISAMPLED"]],
                "scene_output" => &[&[], &["WEAPON"]],
                "native_fx_entry" => &[&[], &["MUZZLE_DEPTH"]],
                _ if source.contains("NativeOutput") => MATERIAL_VARIANTS,
                _ => &[&[]],
            };
            let module =
                ModulePath::from_path(Path::new("/").join(path.strip_prefix("src").unwrap()));
            for flags in variants {
                compile(&resolver, &module, flags);
            }
        }
    }
}

#[test]
fn forward_materials() {
    use wesl::{error::ResolveError, syntax::PathOrigin};

    // Resolve the same embedded Bevy packages as the game, with the desktop
    // pipeline constants that Bevy normally supplies at specialization time.
    struct Packages(FileResolver);
    impl Resolver for Packages {
        fn canonical_path(&self, path: &ModulePath) -> ModulePath {
            let mut path = path.clone();
            if let PathOrigin::Package(name) = &mut path.origin {
                *name = name.rsplit('/').next().unwrap().to_owned();
            }
            path
        }

        fn resolve_source(
            &self,
            path: &ModulePath,
        ) -> Result<std::borrow::Cow<'_, str>, ResolveError> {
            let PathOrigin::Package(name) = &path.origin else {
                return self.0.resolve_source(path);
            };
            if name == "constants" {
                return Ok(
                    "const MATERIAL_BIND_GROUP = 3; const MAX_CASCADES_PER_LIGHT = 4;
                    const MAX_DIRECTIONAL_LIGHTS = 10; const MAX_RECT_LIGHTS = 8;"
                        .into(),
                );
            }
            let mut file = Path::new("vendor/bevy/crates").join(name).join("src");
            file.extend(&path.components);
            Ok(fs::read_to_string(file.with_extension("wesl"))
                .map_err(ResolveError::Io)?
                .into())
        }
    }

    let resolver = Packages(FileResolver::new("src"));
    for (file, extra) in [
        ("/maps/dead_air/stage/storm", &[][..]),
        ("/maps/dead_air/stage/storm", &["VERTEX_COLORS"]),
        ("/maps/dead_air/stage/storm", &["DA_VIEWMODEL"]),
        ("/maps/dead_air/stage/storm", &["DA_ASSET"]),
        (
            "/maps/dead_air/stage/storm",
            &["DA_ASSET", "VERTEX_TANGENTS", "STANDARD_MATERIAL_NORMAL_MAP"],
        ),
        (
            "/maps/dead_air/stage/storm",
            &[
                "DA_ASSET",
                "DA_VIEWMODEL",
                "VERTEX_TANGENTS",
                "STANDARD_MATERIAL_NORMAL_MAP",
            ],
        ),
        ("/maps/dead_air/stage/storm", &["DA_HORIZON"]),
        ("/multiplayer/gear", &[]),
        ("/multiplayer/gear", &["MAY_DISCARD"]),
        (
            "/multiplayer/gear",
            &["MAY_DISCARD", "STANDARD_MATERIAL_NORMAL_MAP"],
        ),
        ("/multiplayer/gear", &["OPTIC_RETICLE"]),
        ("/multiplayer/gear", &["OPTIC_RETICLE", "VERTEX_COLORS"]),
        ("/multiplayer/gear", &["OPTIC_SCANNER"]),
        ("/multiplayer/gear", &["ADDITIVE_SIGHT"]),
        ("/multiplayer/gear", &["WORLD_GLASS"]),
        ("/multiplayer/gear", &["OPTIC_LENS"]),
        ("/multiplayer/gear", &["OPTIC_LENS", "VERTEX_COLORS"]),
        ("/multiplayer/arsenal/camo", &[]),
        (
            "/multiplayer/arsenal/camo",
            &["STANDARD_MATERIAL_NORMAL_MAP"],
        ),
        ("/multiplayer/effect", &[]),
        (
            "/multiplayer/effect",
            &["PREMULTIPLY_ALPHA", "BLEND_PREMULTIPLIED_ALPHA"],
        ),
    ] {
        let mut flags = vec![
            "VERTEX_OUTPUT_INSTANCE_INDEX",
            "VERTEX_POSITIONS",
            "VERTEX_NORMALS",
            "VERTEX_UVS",
            "VERTEX_UVS_A",
        ];
        if file.starts_with("/multiplayer/") {
            flags.push("VERTEX_TANGENTS");
        }
        flags.extend_from_slice(extra);
        compile(&resolver, &ModulePath::from_path(Path::new(file)), &flags);
    }
}

#[test]
fn ray_queries_and_hud() {
    for dir in [
        "src/rendering/hybrid",
        "src/rendering/hybrid/emission",
        "src/rendering/native_film",
        "src/hud",
    ] {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|ext| ext != "wgsl") {
                continue;
            }
            let mut code = fs::read_to_string(&path).unwrap();
            if path.ends_with("trace.wgsl") {
                code.push_str(include_str!("../src/rendering/native_brdf.wesl"));
                code.push_str(include_str!("../src/rendering/native_projector.wesl"));
            }
            validate(path.to_str().unwrap(), &code);
        }
    }
}

fn compile_material(file: &Path, source: String) {
    let module = ModulePath::from_path(Path::new("/").join(file.file_name().unwrap()));
    let mut resolver = VirtualResolver::new();
    resolver.add_module(module.clone(), source.into());
    for flags in MATERIAL_VARIANTS {
        compile(&resolver, &module, flags);
    }
}

// Check each distinct body once, even if several levels share a technique.
#[test]
#[ignore = "compiles the full map catalog and needs the Python exporter"]
fn exported_map_materials() {
    let header = Command::new("python")
        .current_dir("tools")
        .args([
            "-c",
            "from map_shaders import common_source; print(common_source(), end='')",
        ])
        .output()
        .unwrap();
    assert!(
        header.status.success(),
        "{}",
        String::from_utf8_lossy(&header.stderr)
    );
    let header = String::from_utf8(header.stdout).unwrap();
    for folder in fs::read_dir("src/rendering/maps").unwrap() {
        let dir = folder.unwrap().path();
        if !dir.is_dir() {
            continue;
        }
        for entry in fs::read_dir(dir).unwrap() {
            let file = entry.unwrap().path();
            if file.extension().is_none_or(|ext| ext != "wesl") {
                continue;
            }
            compile_material(
                &file,
                format!("{header}{}", fs::read_to_string(&file).unwrap()),
            );
        }
    }

    // Local modules already include the header. Keep the offline suite usable
    // in a fresh checkout, but require every local module of a staged client map.
    let mut seen = std::collections::HashSet::new();
    for entry in fs::read_dir("gameplay/multiplayer").unwrap() {
        let folder = entry.unwrap();
        let catalog = folder.path().join("shader_modules.json");
        let shaders = Path::new("target/assets/levels")
            .join(folder.file_name())
            .join("shaders");
        if !catalog.is_file() || !shaders.is_dir() {
            continue;
        }
        let modules: std::collections::BTreeMap<String, String> =
            serde_json::from_slice(&fs::read(catalog).unwrap()).unwrap();
        for (family, source) in modules {
            if source.starts_with("sha256:") {
                let file = shaders.join(format!("{family}.wesl"));
                let code =
                    fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
                if seen.insert(source) {
                    compile_material(&file, code);
                }
            }
        }
    }
    eprintln!("Compiled {} distinct local map programs", seen.len());
}
