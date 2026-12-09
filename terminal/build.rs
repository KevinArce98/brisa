fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=resources/brisa.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Icon resource 1 is what Explorer, the taskbar and Alt+Tab show for
        // brisa.exe; src/app.rs loads the same resource for the window itself.
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("resources/brisa.ico")
            .set("ProductName", "Brisa")
            .set("FileDescription", "Brisa")
            .set("CompanyName", "Brisa")
            .set("LegalCopyright", "GPL-3.0-only");
        if let Err(error) = resource.compile() {
            println!("cargo:warning=brisa: cannot embed the Windows icon: {error}");
        }
    }
}
