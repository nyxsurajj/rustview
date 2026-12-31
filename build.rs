fn main() {
    for f in ["app.manifest", "app.rc", "assets/icon/app.ico"] { println!("cargo:rerun-if-changed={f}") }
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}\\app.manifest");
    println!("cargo:rerun-if-env-changed=RUSTVIEW_UPDATES");
    // the version is only in Cargo.toml
    let v = std::env::var("CARGO_PKG_VERSION").unwrap();
    embed_resource::compile("app.rc", [format!("VERSION={},0", v.replace('.', ",")), format!("VERSION_TEXT=\"{v}\"")]).manifest_required().unwrap();
}
