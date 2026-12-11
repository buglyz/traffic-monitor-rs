fn main() {
    println!("cargo:rerun-if-changed=assets/app.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let manifest_path = std::path::PathBuf::from("assets/app.manifest");
        if let Ok(abs) = std::fs::canonicalize(&manifest_path) {
            let clean = abs.to_string_lossy();
            let trimmed = clean.strip_prefix(r"\\?\").unwrap_or(&clean);
            println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
            println!("cargo:rustc-link-arg=/MANIFESTINPUT:{trimmed}");
        }
    }
}
