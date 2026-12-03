fn main() {
    // Tauri embeds web/dist at compile time. Without this, editing the frontend
    // and running `cargo build` keeps the stale bundle inside the binary.
    println!("cargo:rerun-if-changed=../web/dist");
    tauri_build::build()
}
