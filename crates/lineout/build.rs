//! Embeds the application icon. Only meaningful when building on Windows for Windows;
//! elsewhere (type-checking on Linux, for example) it does nothing.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/lineout.rc");
    println!("cargo:rerun-if-changed=../../assets/lineout.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let _ = embed_resource::compile("../../assets/lineout.rc", embed_resource::NONE);
    }
}
