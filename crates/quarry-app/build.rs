//! Embeds the app icon and version information into `quarry.exe` when
//! building for Windows. Does nothing for other targets.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/quarry.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icon/quarry.ico")
        .set("ProductName", "Quarry")
        .set("FileDescription", "Quarry database manager")
        .set("CompanyName", "Quarry")
        .set("LegalCopyright", "Quarry — a database manager written in Rust")
        .set("OriginalFilename", "Quarry.exe")
        .set("ProductVersion", &version)
        .set("FileVersion", &version);
    if let Err(e) = res.compile() {
        panic!("failed to embed Windows resources (icon/version): {e}");
    }
}
