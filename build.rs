use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    for path in ["ui/src", "ui/Cargo.toml", "shared/src", "Cargo.lock"] {
        println!("cargo::rerun-if-changed={path}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let build = out.ancestors().find(|path| path.ends_with("build")).unwrap();
    let target = build.ancestors().nth(2).unwrap().join("ui");

    let status = Command::new(env::var_os("CARGO").unwrap())
        .args(["build", "--package", "ui", "--lib", "--profile", "wasm"])
        .args(["--target", "wasm32-unknown-unknown", "--target-dir"])
        .arg(&target)
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTC_WORKSPACE_WRAPPER")
        .status()
        .unwrap();
    assert!(status.success(), "could not build the ui");

    wasm_bindgen_cli_support::Bindgen::new()
        .input_path(target.join("wasm32-unknown-unknown/wasm/ui.wasm"))
        .web(true)
        .unwrap()
        .typescript(false)
        .remove_name_section(true)
        .remove_producers_section(true)
        .generate(out.join("ui"))
        .unwrap();
}
