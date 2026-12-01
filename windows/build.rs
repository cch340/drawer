fn main() {
    println!("cargo:rerun-if-changed=assets/cropmark.rc");
    println!("cargo:rerun-if-changed=assets/cropmark.ico");
    // Without rc.exe (Windows SDK) the app still builds; it only loses the Explorer icon,
    // version info and manifest.
    if let Err(e) = embed_resource::compile("assets/cropmark.rc", embed_resource::NONE).manifest_optional() {
        println!("cargo:warning=couldn't embed the icon and version resource: {e}");
    }
}
