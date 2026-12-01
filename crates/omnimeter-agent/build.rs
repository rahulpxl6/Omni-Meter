use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_tool(exe: &str) -> Option<PathBuf> {
    if let Ok(status) = Command::new(exe).arg("--version").output() {
        if status.status.success() {
            return Some(PathBuf::from(exe));
        }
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

fn rc_escape(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest_dir.parent().unwrap().parent().unwrap();
    let ico = root.join("assets").join("app.ico");
    let manifest = root.join("assets").join("app.manifest");
    println!("cargo:rerun-if-changed={}", ico.display());
    println!("cargo:rerun-if-changed={}", manifest.display());

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("omnimeter.rc");
    let version = env!("CARGO_PKG_VERSION");
    let numeric_version = format!("{},{},{},0", env!("CARGO_PKG_VERSION_MAJOR"), env!("CARGO_PKG_VERSION_MINOR"), env!("CARGO_PKG_VERSION_PATCH"));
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
      VALUE "FileDescription", "OmniMeter Telemetry Agent"
      VALUE "ProductName", "OmniMeter"
      VALUE "CompanyName", "OmniMeter"
      VALUE "LegalCopyright", "Copyright (c) 2026 OmniMeter. MIT License."
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "omnimeter.exe"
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
        if let Some(windres) = find_tool("windres.exe") {
            let obj = out_dir.join("omnimeter_res.o");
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
        }
    } else if let Some(rc) = find_tool("rc.exe") {
        let res = out_dir.join("omnimeter_res.res");
        let status = Command::new(rc)
            .arg("/nologo")
            .arg(format!("/fo{}", res.display()))
            .arg(&rc_path)
            .status()
            .expect("run rc");
        assert!(status.success(), "rc.exe failed");
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
}
