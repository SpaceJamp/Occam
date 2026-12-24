// Embeds the icon (Explorer, Start, shortcuts) and, in release builds, the manifest that makes Windows
// always run Occam.exe as admin. Debug builds skip it so `cargo test` works from a normal terminal.
fn main() {
    println!("cargo:rerun-if-changed=icon.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=occam.manifest");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=.git/logs/HEAD"); // changes with every commit
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").args(args).output().ok().filter(|o| o.status.success());
        out.map_or("unknown".into(), |o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    // Build number: how many commits it has. The commit ends in "-dirty" if built from uncommitted changes.
    let build = git(&["rev-list", "--count", "HEAD"]);
    println!("cargo:rustc-env=OCCAM_BUILD={build}");
    println!("cargo:rustc-env=OCCAM_COMMIT={}", git(&["describe", "--always", "--dirty", "--exclude=*"]));

    // Shown in the exe's Properties.
    let mut macros = vec![format!("BUILD={}", build.parse().unwrap_or(0)), format!("BUILD_TEXT=\"{build}\"")];
    if std::env::var("PROFILE").as_deref() == Ok("release") {
        macros.push("REQUIRE_ADMIN".into());
    }
    embed_resource::compile("icon.rc", &macros).manifest_optional().unwrap();
}
