//! Record the build, not the directory in which an end user runs the app.
//! A source digest distinguishes local solver edits made at the same HEAD.
use sha2::{Digest, Sha256};
use std::{env, fs, path::Path, process::Command};

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .current_dir(root)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn hash_sources(hash: &mut Sha256, root: &Path, path: &Path) {
    if path.is_dir() {
        let mut entries: Vec<_> = fs::read_dir(path)
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        entries.sort();
        for file in entries {
            if !file.is_symlink() && (file.is_dir() || file.extension().is_some_and(|x| x == "rs"))
            {
                hash_sources(hash, root, &file);
            }
        }
    } else {
        let relative = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let bytes = fs::read(path).unwrap();
        hash.update(relative.as_bytes());
        hash.update([0]);
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    }
}

fn main() {
    let own = std::path::PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = own.parent().unwrap().parent().unwrap();
    let mut sources = vec![root.join("Cargo.toml"), root.join("Cargo.lock")];
    for name in [
        "wl-types",
        "wl-physics",
        "wl-solver",
        "wl-materials",
        "wl-project",
        "wl-analysis",
        "wl-studio",
        "wl-data",
        "wl-storage",
        "wl-dataset",
        "wl-provenance",
    ] {
        let dir = root.join("crates").join(name);
        sources.extend([dir.join("Cargo.toml"), dir.join("src")]);
    }
    sources.push(own.join("build.rs"));
    let mut hash = Sha256::new();
    for p in sources {
        println!("cargo:rerun-if-changed={}", p.display());
        hash_sources(&mut hash, root, &p);
    }
    println!("cargo:rustc-env=WL_SOURCE_SHA256={:x}", hash.finalize());
    println!("cargo:rustc-env=WL_TARGET={}", env::var("TARGET").unwrap());
    let rustc = Command::new(env::var_os("RUSTC").unwrap())
        .arg("-V")
        .output()
        .unwrap();
    println!(
        "cargo:rustc-env=WL_RUSTC={}",
        String::from_utf8_lossy(&rustc.stdout).trim()
    );
    if !root.join(".git").exists() {
        return;
    }
    for reference in [
        Some("HEAD".to_owned()),
        git(root, &["symbolic-ref", "-q", "HEAD"]),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(path) = git(root, &["rev-parse", "--git-path", &reference]) {
            let path = root.join(path);
            if path.exists() {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
    }
    if let Some(commit) = git(root, &["rev-parse", "--verify", "HEAD"]) {
        println!("cargo:rustc-env=WL_COMMIT={commit}");
        if let Some(state) = git(
            root,
            &[
                "status",
                "--porcelain",
                "--",
                "Cargo.lock",
                "Cargo.toml",
                "crates",
            ],
        ) {
            println!("cargo:rustc-env=WL_DIRTY={}", !state.is_empty());
        }
    }
}
