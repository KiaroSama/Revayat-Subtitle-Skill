#![forbid(unsafe_code)]

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=../../docs/brand/Logo.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../../docs/brand/Logo.ico")
        .set("ProductName", "Revayat Subsync")
        .set("FileDescription", "Subtitle synchronization")
        .set("LegalCopyright", "Revayat Subtitle contributors")
        .set("OriginalFilename", "subsync.exe")
        .set("ProductVersion", env!("CARGO_PKG_VERSION"))
        .set("FileVersion", env!("CARGO_PKG_VERSION"))
        .compile()?;
    Ok(())
}
