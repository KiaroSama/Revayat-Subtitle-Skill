#![forbid(unsafe_code)]

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        let version = env!("CARGO_PKG_VERSION");
        winresource::WindowsResource::new()
            .set("ProductName", "Revayat Subtitle")
            .set("FileDescription", "Revayat Subtitle command-line tools")
            .set("FileVersion", version)
            .set("ProductVersion", version)
            .set(
                "LegalCopyright",
                "Copyright (C) Revayat Subtitle contributors",
            )
            .set("OriginalFilename", "revayat-subtitle.exe")
            .compile_for("revayat-subtitle")?;
    }
    Ok(())
}
