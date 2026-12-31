//! Builds the web UI into a release of the server, which is then all there is to deploy. Other builds read it from
//! where it was last built, so that working on the server takes no Node.

use std::{
    env,
    error::Error,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rustc-check-cfg=cfg(embed_ui)");
    println!("cargo::rerun-if-changed=build.rs");
    if env::var("PROFILE")? == "release" {
        println!("cargo::rustc-cfg=embed_ui");
        embed_ui()?;
    }
    Ok(())
}

fn embed_ui() -> Result<(), Box<dyn Error>> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ui = workspace.join("ui");
    for source in ["ui/src", "ui/index.html", "ui/vite.config.ts", "ui/package.json", "pnpm-lock.yaml"] {
        let source = workspace.join(source);
        assert!(source.exists(), "{} is gone", source.display());
        println!("cargo::rerun-if-changed={}", source.display());
    }
    let out = PathBuf::from(env::var("OUT_DIR")?);
    let built = out.join("ui");
    let status = Command::new("pnpm")
        .args(["exec", "vite", "build", "--emptyOutDir", "--outDir"])
        .arg(&built)
        .current_dir(&ui)
        .status()
        .map_err(|error| format!("a release of the server builds its UI with pnpm, which did not run: {error}"))?;
    if !status.success() {
        Err("the UI did not build; if its packages are missing, run `pnpm install`")?;
    }
    let mut files = "&[\n".to_owned();
    for dir in [built.clone(), built.join("assets")] {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_file() {
                let name = path.strip_prefix(&built)?.to_str().ok_or("the build names files in ASCII")?;
                writeln!(files, "({name:?}, include_str!(concat!(env!(\"OUT_DIR\"), \"/ui/\", {name:?}))),")?;
            }
        }
    }
    files.push(']');
    fs::write(out.join("ui.rs"), files)?;
    Ok(())
}
