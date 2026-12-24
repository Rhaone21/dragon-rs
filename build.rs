fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    // The firmware WMI classes need administrator rights. The UI gets them at the user's request.
    for binary in ["dragon-rs", "dragon-cli", "dragon-service"] {
        println!("cargo:rustc-link-arg-bin={binary}=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bin={binary}=/MANIFESTUAC:level='requireAdministrator' uiAccess='false'");
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .compile_for(binary)
            .expect("failed to compile the icon resource");
    }
}
