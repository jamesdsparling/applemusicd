use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=ui");
    println!("cargo:rerun-if-changed=data");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("schemas");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::copy(
        "data/dev.applemusicd.Player.gschema.xml",
        out.join("dev.applemusicd.Player.gschema.xml"),
    )
    .unwrap();
    let status = Command::new("glib-compile-schemas")
        .arg(&out)
        .status()
        .expect("glib-compile-schemas is needed to build");
    assert!(status.success(), "glib-compile-schemas failed");
}
