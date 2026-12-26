use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    windows_reactor_setup::as_self_contained();
    embed_app_resources();
}

fn embed_app_resources() {
    println!("cargo:rerun-if-changed=build.rs");
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let icon = manifest_dir.join("../../../assets/brand/borncompress.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let Ok(icon) = icon.canonicalize() else {
        return;
    };
    let Some(rc_exe) = find_rc() else {
        println!("cargo:warning=rc.exe not found; skipping app icon and version resource");
        return;
    };
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string());
    let numbers: Vec<u64> = version
        .split('.')
        .filter_map(|part| part.parse::<u64>().ok())
        .collect();
    let major = numbers.first().copied().unwrap_or(0);
    let minor = numbers.get(1).copied().unwrap_or(0);
    let patch = numbers.get(2).copied().unwrap_or(0);
    let version_commas = format!("{major},{minor},{patch},0");
    let version_dotted = format!("{major}.{minor}.{patch}.0");

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("out dir"));
    let rc_path = out_dir.join("borncompress.rc");
    let res_path = out_dir.join("borncompress.res");
    let icon_path = icon.display().to_string().replace('\\', "\\\\");
    let rc = format!(
        r#"1 ICON "{icon_path}"
1 VERSIONINFO
FILEVERSION {version_commas}
PRODUCTVERSION {version_commas}
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "BornCompress"
      VALUE "FileDescription", "BornCompress"
      VALUE "FileVersion", "{version_dotted}"
      VALUE "InternalName", "BornCompress"
      VALUE "OriginalFilename", "BornCompress.exe"
      VALUE "ProductName", "BornCompress"
      VALUE "ProductVersion", "{version_dotted}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
    );
    fs::write(&rc_path, rc).expect("write rc file");
    let status = Command::new(rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status();
    match status {
        Ok(status) if status.success() => {
            println!("cargo:rustc-link-arg={}", res_path.display());
        }
        Ok(status) => {
            println!("cargo:warning=rc.exe failed with {status}; skipping app icon");
        }
        Err(error) => {
            println!("cargo:warning=could not run rc.exe: {error}; skipping app icon");
        }
    }
}

fn find_rc() -> Option<PathBuf> {
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut candidates: Vec<PathBuf> = fs::read_dir(kits)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("x64").join("rc.exe"))
        .filter(|path| path.is_file())
        .collect();
    candidates.sort();
    candidates.pop()
}
