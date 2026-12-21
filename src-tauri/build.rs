fn main() {
    // Re-copy sidecars to target/ when `npm run binaries` replaces them.
    println!("cargo:rerun-if-changed=binaries");
    tauri_build::build()
}
