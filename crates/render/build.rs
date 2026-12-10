//! Builds bgfx from the sources in `.tools`, makes Rust declarations from its C
//! header and compiles the shaders. `npm run setup` fetches what is needed.

use std::env;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let here = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let tools = here.join("../../.tools");
    let [bx, bimg, bgfx] = ["bx", "bimg", "bgfx"].map(|name| tools.join(name));
    assert!(
        bgfx.join("include").exists(),
        "bgfx is missing from .tools. Run: npm run setup"
    );
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let target = env::var("TARGET").unwrap();
    let web = target.contains("emscripten");

    library(&bx, &bimg, &bgfx, &target);
    bindings(&here, &tools, &bx, &bgfx, &out, web);
    shaders(&here, &bgfx, &out, web);
}

fn library(bx: &Path, bimg: &Path, bgfx: &Path, target: &str) {
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++20")
        .warnings(false)
        .define("BX_CONFIG_DEBUG", "0")
        .define("ASTCENC_F16C", "0")
        .define("ASTCENC_NEON", "0")
        .include(bx.join("include"))
        .include(bx.join("3rdparty"))
        .include(bimg.join("include"))
        .include(bimg.join("3rdparty/astc-encoder/include"))
        .include(bgfx.join("include"))
        .include(bgfx.join("3rdparty"))
        .include(bgfx.join("3rdparty/khronos"))
        .file(bx.join("src/amalgamated.cpp"))
        .file(bimg.join("src/image.cpp"))
        .file(bimg.join("3rdparty/astc-encoder/astcenc-amalgamated.cpp"))
        .file(bimg.join("3rdparty/astc-encoder/source/astcenc_symbolic_physical.cpp"))
        .file(bgfx.join("src/amalgamated.cpp"))
        .flag("-fno-exceptions")
        .flag("-fno-rtti");
    if target.contains("apple-darwin") {
        build.include(bx.join("include/compat/osx"));
        // bgfx's Mac sources are Objective-C++.
        build.flag("-x").flag("objective-c++");
        build.flag("-mmacosx-version-min=13.0");
    } else if target.contains("linux") {
        build.include(bx.join("include/compat/linux"));
    }
    build.compile("bgfx");

    if target.contains("apple-darwin") {
        for framework in [
            "Cocoa",
            "IOKit",
            "QuartzCore",
            "Metal",
            "MetalKit",
            "VideoToolbox",
            "CoreMedia",
            "CoreVideo",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
}

fn bindings(here: &Path, tools: &Path, bx: &Path, bgfx: &Path, out: &Path, web: bool) {
    let header = here.join("src/wrapper.h");
    let mut bindings = bindgen::Builder::default()
        .header(header.to_str().unwrap())
        .clang_arg(format!("-I{}", bgfx.join("include").display()))
        .clang_arg(format!("-I{}", bx.join("include").display()))
        .allowlist_function("bgfx_.*")
        .allowlist_type("bgfx_.*")
        .allowlist_var("(BGFX|K)_.*")
        .prepend_enum_name(false)
        // Their examples are C, which Rust would try to run as tests.
        .generate_comments(false);
    if web {
        let sysroot = tools.join("emsdk/upstream/emscripten/cache/sysroot");
        bindings = bindings
            .clang_arg(format!("--sysroot={}", sysroot.display()))
            // Without this, bindgen leaves every function out for wasm.
            .clang_arg("-fvisibility=default");
        // Emscripten's headers expect these from its own, newer, clang.
        for (name, suffix) in [
            ("INT8", ""),
            ("UINT8", ""),
            ("INT16", ""),
            ("UINT16", ""),
            ("INT32", ""),
            ("UINT32", "U"),
            ("INT64", "LL"),
            ("UINT64", "ULL"),
        ] {
            let paste = if suffix.is_empty() {
                String::new()
            } else {
                format!("##{suffix}")
            };
            bindings = bindings.clang_arg(format!("-D__{name}_C(c)=c{paste}"));
        }
    }
    bindings
        .generate()
        .expect("bgfx's header could not be read")
        .write_to_file(out.join("bgfx.rs"))
        .unwrap();
    println!("cargo:rerun-if-changed={}", header.display());
}

/// Writes `shaders.rs`, with a constant for each compiled shader.
fn shaders(here: &Path, bgfx: &Path, out: &Path, web: bool) {
    let source = here.join("shaders");
    println!("cargo:rerun-if-changed={}", source.display());
    let compiler = fs::read_dir(bgfx.join(".build"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|system| system.path().join("bin/shadercRelease"))
        .find(|path| path.exists())
        .expect("the shader compiler is missing. Run: npm run setup");

    let mut names: Vec<String> = fs::read_dir(&source)
        .unwrap()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|name| name.strip_suffix(".sc").map(str::to_owned))
        .filter(|name| name.starts_with("vs_") || name.starts_with("fs_"))
        .collect();
    names.sort();

    let (platform, profile) = if web {
        ("asm.js", "300_es")
    } else {
        ("osx", "metal")
    };
    let mut constants = String::new();
    for name in names {
        let binary = out.join(format!("{name}.bin"));
        let kind = if name.starts_with("vs_") {
            "vertex"
        } else {
            "fragment"
        };
        let done = Command::new(&compiler)
            .current_dir(&source)
            .args(["-f", &format!("{name}.sc"), "--type", kind])
            .args(["--varyingdef", "varying.def.sc"])
            .args(["--platform", platform, "-p", profile])
            .arg("-i")
            .arg(bgfx.join("src"))
            .arg("-o")
            .arg(&binary)
            .output()
            .expect("the shader compiler could not be run");
        assert!(
            done.status.success(),
            "{name}.sc did not compile:\n{}{}",
            String::from_utf8_lossy(&done.stdout),
            String::from_utf8_lossy(&done.stderr),
        );
        writeln!(
            constants,
            "pub const {}: &[u8] = include_bytes!({:?});",
            name.to_uppercase(),
            binary.display().to_string()
        )
        .unwrap();
    }
    fs::write(out.join("shaders.rs"), constants).unwrap();
}
