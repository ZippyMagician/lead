use std::path::PathBuf;
use std::process::Command;
use std::{env, fs, io};

fn main() -> io::Result<()> {
    embed_imports()?;
    embed_git_hash();

    Ok(())
}

fn embed_imports() -> io::Result<()> {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let std = manifest.join("std");

    println!("cargo::rerun-if-changed={}", std.display());
    println!("cargo::rerun-if-changed=build.rs");

    let mut entries = Vec::new();
    for file in fs::read_dir(std)? {
        let file = file?;
        if file.file_type()?.is_file() {
            let path = file.path();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            entries.push((name, path));
        }
    }

    entries.sort();
    let mut code = format!("pub const IMPORTS: [(&str, &str); {}] = [\n", entries.len());
    for (name, path) in &entries {
        code.push_str(&format!("   ({:?}, include_str!({:?})),\n", name, path.to_string_lossy(),));
    }
    code.push_str("];\n");

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("std_imports.rs"), code)
}

fn embed_git_hash() {
    println!("cargo::rerun-if-changed=.git/HEAD");

    let output = Command::new("git").args(&["rev-parse", "--short=10", "HEAD"]).output();
    match output {
        Ok(output) => {
            let rev = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if rev.is_empty() {
                println!("cargo:warning=could not find hash via `git rev-parse`.");
                return;
            }
            println!("cargo:rustc-env=LEAD_BUILD_HASH={rev}");
        }
        Err(e) => {
            println!("cargo:warning=could not find hash via `git rev-parse`: {e}.");
        }
    }
}
