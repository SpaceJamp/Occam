// Embeds assets/icon.ico so occam.exe shows the logo in Explorer, Start and shortcuts.
fn main() {
    println!("cargo:rerun-if-changed=icon.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    embed_resource::compile("icon.rc", embed_resource::NONE).manifest_optional().unwrap();
}
