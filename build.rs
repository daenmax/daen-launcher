use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/logo/logo_图标组.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let icon = root
        .join("assets")
        .join("logo")
        .join("logo_图标组.ico")
        .canonicalize()
        .expect("应用图标不存在");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "2.0.0".into());
    let numeric = format!("{}.0", version.replace('.', ","));
    let quote = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let rc = format!(
        "#pragma code_page(65001)\n#include <windows.h>\n1 ICON \"{}\"\n1 VERSIONINFO\nFILEVERSION {numeric}\nPRODUCTVERSION {numeric}\nFILEOS VOS_NT_WINDOWS32\nFILETYPE VFT_APP\nBEGIN\n  BLOCK \"StringFileInfo\"\n  BEGIN\n    BLOCK \"040904B0\"\n    BEGIN\n      VALUE \"ProductName\", \"Daen Launcher\\0\"\n      VALUE \"FileDescription\", \"Daen Launcher\\0\"\n      VALUE \"FileVersion\", \"{version}\\0\"\n      VALUE \"ProductVersion\", \"{version}\\0\"\n      VALUE \"CompanyName\", \"DaenMax\\0\"\n      VALUE \"LegalCopyright\", \"MIT License\\0\"\n    END\n  END\n  BLOCK \"VarFileInfo\"\n  BEGIN\n    VALUE \"Translation\", 0x409, 1200\n  END\nEND\n",
        quote(&icon.display().to_string())
    );
    let rc_path = out.join("daen-launcher.rc");
    fs::write(&rc_path, rc).expect("写入资源文件失败");
    if let Err(e) = embed_resource::compile_for(&rc_path, ["DaenLauncher"], embed_resource::NONE)
        .manifest_required()
    {
        panic!("编译 Windows 资源失败: {e:?}");
    }
}
