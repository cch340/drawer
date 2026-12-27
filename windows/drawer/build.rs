fn main() {
    println!("cargo:rerun-if-changed=assets/drawer.rc");
    println!("cargo:rerun-if-changed=assets/drawer.ico");
    println!("cargo:rerun-if-changed=assets/drawer.manifest");
    google_client();
    // Without rc.exe (Windows SDK) the app still builds; it only loses the Explorer icon,
    // version info and manifest.
    if let Err(e) = embed_resource::compile("assets/drawer.rc", embed_resource::NONE).manifest_optional() {
        println!("cargo:warning=couldn't embed the icon and version resource: {e}");
    }
}

/// What Drawer signs in to Google with: `DRAWER_GOOGLE_CLIENT` (the file's text, on GitHub), or
/// the file in `~/.drawer-google`. Never in the source: the repo is public, and Google's terms
/// don't allow it there. Without either, the app builds and says that it can't sync.
fn google_client() {
    let file = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".drawer-google\client.json");
    println!("cargo:rerun-if-env-changed=DRAWER_GOOGLE_CLIENT");
    println!("cargo:rerun-if-changed={}", file.display());
    let text = std::env::var("DRAWER_GOOGLE_CLIENT").ok().filter(|t| !t.is_empty()).or_else(|| std::fs::read_to_string(&file).ok());
    // Written to a file, as what's printed here can end up in a log.
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets it")).join("google-client.json");
    std::fs::write(out, text.unwrap_or_default()).expect("a file for the build");
}
