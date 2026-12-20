#![forbid(unsafe_code)]

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../docs/brand/Logo.ico");
    #[cfg(windows)]
    {
        let version = env!("CARGO_PKG_VERSION");
        winresource::WindowsResource::new()
            .set_icon("../../docs/brand/Logo.ico")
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
