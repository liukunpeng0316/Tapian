use std::{env, fs, path::PathBuf, process::Command};

// Cargo can invoke the MSVC linker without putting the Windows SDK on PATH.
fn resource_compiler() -> PathBuf {
    if let Some(bin) = env::var_os("WindowsSdkVerBinPath") {
        let rc = PathBuf::from(bin).join("x64/rc.exe");
        if rc.is_file() {
            return rc;
        }
    }
    let sdk = env::var_os("WindowsSdkDir").map(PathBuf::from).or_else(|| {
        env::var_os("ProgramFiles(x86)").map(|p| PathBuf::from(p).join("Windows Kits/10"))
    });
    sdk.and_then(|root| fs::read_dir(root.join("bin")).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|dir| dir.path().join("x64/rc.exe"))
        .filter(|rc| rc.is_file())
        .max()
        .unwrap_or_else(|| "rc.exe".into())
}

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=resources/Tapian.ico");
    println!("cargo:rerun-if-changed=resources/translate.rc");
    println!("cargo:rerun-if-changed=prepare-ocr.ps1");
    println!("cargo:rerun-if-env-changed=TAPIAN_OCR_DIR");
    let ocr = env::var_os("TAPIAN_OCR_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap())
                .parent()
                .unwrap()
                .join("build/ocr-static")
        });
    for file in [
        "install/lib/leptonica-1.87.0.lib",
        "build-tess/Release/tesseract55.lib",
        "eng.traineddata",
    ] {
        let path = ocr.join(file);
        if !path.is_file() {
            assert!(
                Command::new("powershell.exe")
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-File",
                        "prepare-ocr.ps1",
                        "-Cache"
                    ])
                    .arg(&ocr)
                    .status()
                    .expect("Cannot launch OCR preparation")
                    .success(),
                "English OCR preparation failed"
            );
        }
        assert!(path.is_file(), "Missing {}", path.display());
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!(
        "cargo:rustc-env=TAPIAN_ENGLISH_DATA={}",
        ocr.join("eng.traineddata").display()
    );
    println!(
        "cargo:rustc-link-search=native={}",
        ocr.join("build-tess/Release").display()
    );
    println!(
        "cargo:rustc-link-search=native={}",
        ocr.join("install/lib").display()
    );
    println!("cargo:rustc-link-lib=static=tesseract55");
    println!("cargo:rustc-link-lib=static=leptonica-1.87.0");
    println!("cargo:rustc-link-lib=libcpmt");
    println!("cargo:rustc-link-arg-bins=/PDBALTPATH:%_PDB%");
    println!("cargo:rerun-if-env-changed=WindowsSdkDir");
    println!("cargo:rerun-if-env-changed=WindowsSdkVerBinPath");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let rc = out.join("Tapian.rc");
    let res = out.join("Tapian.res");
    let version = env!("CARGO_PKG_VERSION");
    let (base, revision) = version.split_once("-preview.").unwrap_or((version, "0"));
    let numbers = format!("{},{}", base.replace('.', ","), revision);
    let flags = if version == base { 0 } else { 2 }; // VS_FF_PRERELEASE
    let script = format!(
        r#"
101 ICON "resources\\Tapian.ico"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEFLAGSMASK 0x3fL
FILEFLAGS {flags}
FILEOS 0x40004L
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "080404B0"
        BEGIN
            VALUE "FileDescription", "拓片"
            VALUE "FileVersion", "{version}"
            VALUE "OriginalFilename", "Tapian.exe"
            VALUE "ProductName", "拓片"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0804, 1200
    END
END
"#
    );
    let mut script = script;
    script.push_str(include_str!("resources/translate.rc"));
    fs::write(&rc, script).unwrap();
    let status = Command::new(resource_compiler())
        .args(["/nologo", "/c65001", "/fo"])
        .arg(&res)
        .arg(rc)
        .status()
        .expect("Install the Windows SDK with the Visual Studio C++ build tools");
    assert!(
        status.success(),
        "Could not compile Windows icon and version resources"
    );
    println!("cargo:rustc-link-arg-bins={}", res.display());
}
