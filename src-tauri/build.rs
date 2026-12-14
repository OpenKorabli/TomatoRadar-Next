fn main() {
    // Recompile the Windows resource even when only the app icon changes.
    println!("cargo:rerun-if-changed=icons/icon.ico");
    tauri_build::build()
}
