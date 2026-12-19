fn main() {
    println!("cargo:rerun-if-changed=assets/drawer.rc");
    println!("cargo:rerun-if-changed=assets/drawer.ico");
    println!("cargo:rerun-if-changed=assets/drawer.manifest");
    // Without rc.exe (Windows SDK) the app still builds; it only loses the Explorer icon,
    // version info and manifest.
    if let Err(e) = embed_resource::compile("assets/drawer.rc", embed_resource::NONE).manifest_optional() {
        println!("cargo:warning=couldn't embed the icon and version resource: {e}");
    }
}
