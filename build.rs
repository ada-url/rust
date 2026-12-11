use regex::Regex;
use std::fmt::{Display, Formatter};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::{env, fmt};

#[derive(Clone, Debug)]
pub struct Target {
    pub architecture: String,
    pub vendor: String,
    pub system: Option<String>,
    pub abi: Option<String>,
}

impl Target {
    pub fn as_strs(&self) -> (&str, &str, Option<&str>, Option<&str>) {
        (
            self.architecture.as_str(),
            self.vendor.as_str(),
            self.system.as_deref(),
            self.abi.as_deref(),
        )
    }
}

impl Display for Target {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        write!(f, "{}-{}", &self.architecture, &self.vendor)?;

        if let Some(ref system) = self.system {
            write!(f, "-{}", system)
        } else {
            Ok(())
        }?;

        if let Some(ref abi) = self.abi {
            write!(f, "-{}", abi)
        } else {
            Ok(())
        }
    }
}

pub fn ndk() -> String {
    env::var("ANDROID_NDK").expect("ANDROID_NDK variable not set")
}

pub fn target_arch(arch: &str) -> &str {
    match arch {
        "armv7" => "arm",
        "aarch64" => "arm64",
        "i686" => "x86",
        arch => arch,
    }
}

fn host_tag() -> &'static str {
    // Because this is part of build.rs, the target_os is actually the host system
    if cfg!(target_os = "windows") {
        "windows-x86_64"
    } else if cfg!(target_os = "linux") {
        "linux-x86_64"
    } else if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else {
        panic!("host os is not supported")
    }
}

/// Get NDK major version from source.properties
fn ndk_major_version(ndk_dir: &Path) -> u32 {
    // Capture version from the line with Pkg.Revision
    let re = Regex::new(r"Pkg.Revision = (\d+)\.(\d+)\.(\d+)").unwrap();
    // There's a source.properties file in the ndk directory, which contains
    let mut source_properties =
        File::open(ndk_dir.join("source.properties")).expect("Couldn't open source.properties");
    let mut buf = String::new();
    source_properties
        .read_to_string(&mut buf)
        .expect("Could not read source.properties");
    // Capture version info
    let captures = re
        .captures(&buf)
        .expect("source.properties did not match the regex");
    // Capture 0 is the whole line of text
    captures[1].parse().expect("could not parse major version")
}

fn main() {
    // By default the bundled C++ `ada` sources are compiled and linked
    // statically (the `bundled` feature, enabled by default). Disabling the
    // `bundled` feature (e.g. `default-features = false`) skips that compile and
    // instead links against an externally provided ada library. This is useful
    // when ada is already provided by the host build system (e.g. Bazel, CMake,
    // or a distro package), where compiling the bundled copy would otherwise
    // produce a second, duplicate copy of ada in the final binary.
    //
    // When the `bundled` feature is disabled, these optional environment
    // variables configure how the external ada is linked:
    //
    //   ADA_LIB_DIR   directory added to the link search path.
    //   ADA_LIB_NAME  library to link, passed verbatim to `cargo:rustc-link-lib`
    //                 (e.g. `ada` or `static=ada`).
    //
    // If neither is provided, no link directive is emitted, leaving it to the
    // host build system to provide the ada symbols at final link time. The
    // external ada must expose the same C ABI (`ada_*`) and be ABI-compatible
    // with this crate's version.
    println!("cargo:rerun-if-env-changed=ADA_LIB_DIR");
    println!("cargo:rerun-if-env-changed=ADA_LIB_NAME");
    if !cfg!(feature = "bundled") {
        if let Some(dir) = env::var_os("ADA_LIB_DIR") {
            println!(
                "cargo:rustc-link-search=native={}",
                Path::new(&dir).display()
            );
        }
        if let Ok(name) = env::var("ADA_LIB_NAME")
            && !name.is_empty()
        {
            println!("cargo:rustc-link-lib={name}");
        }
        return;
    }

    let target_str = env::var("TARGET").unwrap();
    let target: Vec<String> = target_str.split('-').map(|s| s.into()).collect();
    assert!(target.len() >= 2, "Failed to parse TARGET {}", target_str);

    let abi = if target.len() > 3 {
        Some(target[3].clone())
    } else {
        None
    };

    let system = if target.len() > 2 {
        Some(target[2].clone())
    } else {
        None
    };

    let target = Target {
        architecture: target[0].clone(),
        vendor: target[1].clone(),
        system,
        abi,
    };

    let mut build = cc::Build::new();
    build
        .file("./deps/ada.cpp")
        .include("./deps")
        .cpp(true)
        .std("c++20")
        .define("ADA_INCLUDE_URL_PATTERN", "0");

    let compile_target_arch = env::var("CARGO_CFG_TARGET_ARCH").expect("CARGO_CFG_TARGET_ARCH");
    let compile_target_os = env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS");
    let compile_target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let compile_target_feature = env::var("CARGO_CFG_TARGET_FEATURE");
    // Except for Emscripten target (which emulates POSIX environment), compile to Wasm via WASI SDK
    // which is currently the only standalone provider of stdlib for compilation of C/C++ libraries.

    match target.system.as_deref() {
        Some("android" | "androideabi") => {
            let ndk = ndk();
            let major = ndk_major_version(Path::new(&ndk));
            if major < 22 {
                build
                    .flag(format!("--sysroot={}/sysroot", ndk))
                    .flag(format!(
                        "-isystem{}/sources/cxx-stl/llvm-libc++/include",
                        ndk
                    ));
            } else {
                // NDK versions >= 22 have the sysroot in the llvm prebuilt by
                let host_toolchain = format!("{}/toolchains/llvm/prebuilt/{}", ndk, host_tag());
                // sysroot is stored in the prebuilt llvm, under the host
                build.flag(format!("--sysroot={}/sysroot", host_toolchain));
            }
        }
        _ => {
            if compile_target_arch.starts_with("wasm") && compile_target_os != "emscripten" {
                let wasi_sdk = env::var("WASI_SDK").unwrap_or_else(|_| "/opt/wasi-sdk".to_owned());
                assert!(
                    Path::new(&wasi_sdk).exists(),
                    "WASI SDK not found at {wasi_sdk}"
                );
                build.compiler(format!("{wasi_sdk}/bin/clang++"));
                let wasi_sysroot_lib = match compile_target_feature {
                    _ if compile_target_env == "p2" => "wasm32-wasip2",
                    Ok(compile_target_feature) if compile_target_feature.contains("atomics") => {
                        "wasm32-wasip1-threads"
                    }
                    _ => "wasm32-wasip1",
                };
                let sysroot_lib = format!("{wasi_sdk}/share/wasi-sysroot/lib/{wasi_sysroot_lib}");
                // wasi-sdk 27+ split libc++/libc++abi into `eh/` (exceptions) and
                // `noeh/` (no exceptions) subdirectories. We build with
                // `-fno-exceptions`, so add the `noeh` variant to the search path
                // when it exists; older wasi-sdk keeps these libs flat in `sysroot_lib`.
                let noeh_lib = format!("{sysroot_lib}/noeh");
                let has_noeh_lib = Path::new(&noeh_lib).exists();
                if has_noeh_lib {
                    println!("cargo:rustc-link-search={noeh_lib}");
                }
                // `sysroot_lib` itself holds wasi-sdk's libc. On WASI targets Rust
                // links its own copy of libc together with a matching startup object
                // (crt1), and a libc from a different wasi-libc version found first
                // on the search path may lack symbols that crt1 needs (for example
                // `__wasi_init_tp`). So only add this directory when something has
                // to come from it: libc on wasm32-unknown-unknown, where Rust has
                // none, or libc++abi on older wasi-sdk.
                if compile_target_os == "unknown" || !has_noeh_lib {
                    println!("cargo:rustc-link-search={sysroot_lib}");
                }
                // Wasm exceptions are new and not yet supported by WASI SDK.
                build.flag("-fno-exceptions");
                // WASI SDK only has libc++ available.
                build.cpp_set_stdlib("c++");
                // Explicitly link C++ ABI to avoid linking errors (it takes care of C++ -> C "lowering").
                println!("cargo:rustc-link-lib=c++abi");
                // Because Ada is a pure parsing library that doesn't need any OS syscalls,
                // it's also possible to compile it to wasm32-unknown-unknown.
                // This still requires WASI SDK for libc & libc++, but then we need a few hacks / overrides to get a pure Wasm w/o imports instead.
                if compile_target_os == "unknown" {
                    build.target("wasm32-wasip1");
                    println!("cargo:rustc-link-lib=c");
                    build.file("./deps/wasi_to_unknown.cpp");
                }
            }

            let compiler = build.get_compiler();
            // Note: it's possible to use Clang++ explicitly on Windows as well, so this check
            // should be specifically for "is target compiler MSVC" and not "is target OS Windows".
            if compiler.is_like_msvc() {
                build.static_crt(true);
                link_args::windows! {
                    unsafe {
                        no_default_lib(
                            "libcmt.lib",
                        );
                    }
                }
            } else if compiler.is_like_clang() && cfg!(feature = "libcpp") {
                build.cpp_set_stdlib("c++");
            }
        }
    }

    // `cc` compiles with -fPIC, where default visibility makes GCC assume ada's
    // global functions can be interposed at load time, so it does not inline
    // or optimize across them. Nothing needs them exported dynamically: the
    // static library is linked straight into the Rust artifact.
    if !build.get_compiler().is_like_msvc() {
        build.flag("-fvisibility=hidden");
    }

    // Optionally compile the bundled C++ (ada) with a sanitizer. This is used
    // by the AddressSanitizer CI job so that FFI allocations (e.g. the result
    // `ada_parse` always heap-allocates) are instrumented and leaks/errors
    // inside ada itself are caught. Enable with `ADA_SANITIZE=address` and a
    // matching `RUSTFLAGS=-Zsanitizer=address`; use a clang toolchain (CC/CXX)
    // so the C++ shares the LLVM sanitizer runtime that rustc links in.
    println!("cargo:rerun-if-env-changed=ADA_SANITIZE");
    if let Ok(sanitizer) = env::var("ADA_SANITIZE")
        && !sanitizer.is_empty()
    {
        build.flag(format!("-fsanitize={sanitizer}"));
        build.flag("-fno-omit-frame-pointer");
    }

    build.compile("ada");
}
