#![forbid(unsafe_code)]

fn main() -> std::io::Result<()> {
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set("ProductName", "Revayat Subsync")
        .set("FileDescription", "Subtitle synchronization")
        .set("LegalCopyright", "Revayat Subtitle contributors")
        .set("OriginalFilename", "subsync.exe")
        .set("ProductVersion", env!("CARGO_PKG_VERSION"))
        .set("FileVersion", env!("CARGO_PKG_VERSION"))
        .compile()?;
    Ok(())
}
