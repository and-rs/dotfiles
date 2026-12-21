use std::{env, fs, path::PathBuf};

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest directory"));
    let inputs = [
        "Cargo.toml",
        "Cargo.lock",
        "build.rs",
        "src/lib.rs", // TODO(ex4): Update the build ID inputs after retiring the handoff.
        "src/main.rs",
        "src/plugin.rs",
        "src/pane_keys.rs",
        "src/flash.rs",
        "src/flash/view.rs",
        "src/flash/search.rs",
    ];
    let mut hash = 0x6c62272e07bb014262b821756295c58du128;
    for input in inputs {
        println!("cargo:rerun-if-changed={input}");
        for byte in input
            .bytes()
            .chain([0])
            .chain(fs::read(root.join(input)).expect("build identity input"))
            .chain([0xff])
        {
            hash ^= u128::from(byte);
            hash = hash.wrapping_mul(0x0000000001000000000000000000013b);
        }
    }
    println!("cargo:rustc-env=PANE_KEYS_BUILD_ID={hash:032x}");
}
