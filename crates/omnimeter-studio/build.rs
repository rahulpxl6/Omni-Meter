use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_on_path(exe: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(exe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_gnu_tool(exe: &str) -> Option<PathBuf> {
    if let Some(p) = find_on_path(exe) {
        return Some(p);
    }
    if let Ok(local) = env::var("LOCALAPPDATA") {
        let candidate = Path::new(&local)
            .join("Programs")
            .join("Toolchain")
            .join("mingw64")
            .join("bin")
            .join(exe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_msvc_rc() -> Option<PathBuf> {
    for var in [
        "RC",
        "RC_x86_64_pc_windows_msvc",
        "RC_x86_64-pc-windows-msvc",
    ] {
        if let Some(val) = env::var_os(var) {
            let p = PathBuf::from(&val);
            if p.is_file() {
                return Some(p);
            }
            if let Some(found) = find_on_path(&val.to_string_lossy()) {
                return Some(found);
            }
        }
    }
    if let Some(p) = find_on_path("rc.exe") {
        return Some(p);
    }
    let sdk_arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86") => "x86",
        _ => "x64",
    };
    for env_root in ["ProgramFiles(x86)", "ProgramFiles"] {
        let Some(base) = env::var_os(env_root) else {
            continue;
        };
        let bin_dir = Path::new(&base).join("Windows Kits").join("10").join("bin");
        let Ok(entries) = fs::read_dir(&bin_dir) else {
            continue;
        };
        let mut versions: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        versions.reverse();
        for ver_dir in versions {
            let candidate = ver_dir.join(sdk_arch).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Ok(local) = env::var("LOCALAPPDATA") {
        let candidate = Path::new(&local)
            .join("Programs")
            .join("Toolchain")
            .join("sdk-bin")
            .join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn stamp_manifest(src: &Path, dst: &Path, numeric_version: &str) {
    let raw = fs::read_to_string(src).expect("read app.manifest");
    let stamped: String = raw
        .lines()
        .map(|line| {
            if line.contains("<assemblyIdentity") && line.contains("name=\"OmniMeter\"") {
                format!("  <assemblyIdentity type=\"win32\" name=\"OmniMeter\" version=\"{numeric_version}\"/>")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        stamped.contains("Microsoft.Windows.Common-Controls"),
        "app.manifest must require Common-Controls v6"
    );
    fs::write(dst, stamped).expect("write stamped app.manifest");
}

fn rc_escape(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest_dir.parent().unwrap().parent().unwrap();
    let ico = root.join("assets").join("app.ico");
    let manifest_src = root.join("assets").join("app.manifest");
    println!("cargo:rerun-if-changed={}", ico.display());
    println!("cargo:rerun-if-changed={}", manifest_src.display());

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let manifest = out_dir.join("app.manifest");
    let rc_path = out_dir.join("omnimeter_studio.rc");
    let version = env!("CARGO_PKG_VERSION");
    let numeric_version = format!(
        "{},{},{},0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    let manifest_dot_version = format!(
        "{}.{}.{}.0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    stamp_manifest(&manifest_src, &manifest, &manifest_dot_version);
    let rc_body = format!(
        r#"#pragma code_page(65001)
1 ICON "{ico}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {numeric_version}
PRODUCTVERSION {numeric_version}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "OmniMeter Studio Command Center"
      VALUE "ProductName", "OmniMeter Studio"
      VALUE "CompanyName", "OmniMeter"
      VALUE "LegalCopyright", "Copyright (c) 2026 OmniMeter. MIT License."
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "omnimeter-studio.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        ico = rc_escape(&ico),
        manifest = rc_escape(&manifest),
    );
    fs::write(&rc_path, rc_body).expect("write rc");

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "gnu" {
        let windres = find_gnu_tool("windres.exe").expect(
            "windres.exe not found; refusing to build omnimeter-studio.exe without manifest/icon",
        );
        let obj = out_dir.join("studio_res.o");
        let status = Command::new(windres)
            .arg("-O")
            .arg("coff")
            .arg("-i")
            .arg(&rc_path)
            .arg("-o")
            .arg(&obj)
            .status()
            .expect("run windres");
        assert!(status.success(), "windres failed");
        println!("cargo:rustc-link-arg-bins={}", obj.display());
        emit_no_default_manifest_spec(&out_dir);
    } else {
        let rc = find_msvc_rc().expect(
            "Windows SDK rc.exe not found; refusing to build omnimeter-studio.exe without ComCtl32 v6 manifest/icon",
        );
        let res = out_dir.join("studio_res.res");
        let status = Command::new(&rc)
            .arg("/nologo")
            .arg(format!("/fo{}", res.display()))
            .arg(&rc_path)
            .status()
            .expect("run rc");
        assert!(status.success(), "rc.exe failed");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
}

fn emit_no_default_manifest_spec(out_dir: &Path) {
    let gcc = find_gnu_tool("x86_64-w64-mingw32-gcc.exe").or_else(|| find_gnu_tool("gcc.exe"));
    let Some(gcc) = gcc else { return };
    let Ok(out) = Command::new(gcc).arg("-dumpspecs").output() else {
        return;
    };
    if !out.status.success() {
        return;
    }
    let specs = String::from_utf8_lossy(&out.stdout);
    let mut lines = specs.lines();
    while let Some(line) = lines.next() {
        if line.trim() == "*endfile:" {
            let mut body = Vec::new();
            for next in lines.by_ref() {
                if next.trim().is_empty() || next.starts_with('*') {
                    break;
                }
                let cleaned = next.replace("%{!shared:%:if-exists(default-manifest.o%s)}", "");
                body.push(cleaned);
            }
            if !body.is_empty() {
                let spec_path = out_dir.join("no_default_manifest.specs");
                let content = format!("*endfile:\n{}\n\n", body.join("\n"));
                if fs::write(&spec_path, content).is_ok() {
                    println!("cargo:rustc-link-arg-bins=-specs={}", spec_path.display());
                }
            }
            break;
        }
    }
}
