// Shared by the two native Windows binaries.
pub fn embed(description: &str) {
    let icon = "../../assets/images/logo.ico";
    println!("cargo:rerun-if-changed={icon}");
    let version = env!("CARGO_PKG_VERSION");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(icon)
        .set_language(0x0804)
        .set("ProductName", "RuShell")
        .set("CompanyName", "OPC")
        .set("FileDescription", description)
        .set("ProductVersion", version)
        .set("FileVersion", version)
        .set("LegalCopyright", "MIT License");
    // gpui_platform already embeds the asInvoker, Windows 10 and PerMonitorV2
    // manifest in both binaries. A second RT_MANIFEST conflicts in GNU ld.
    resource.compile().expect("compile Windows resources");
}
