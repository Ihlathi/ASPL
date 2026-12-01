fn main() {
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon = "../assets/icon.ico";
        println!("cargo:rerun-if-changed=build.rs");
        println!("cargo:rerun-if-changed={icon}");
        winresource::WindowsResource::new()
            .set_icon(icon)
            .compile_for("aspl-patcher")
            .expect("failed to embed the ASPL Patcher icon");
    }
}
