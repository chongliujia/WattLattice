//! A run directory is immutable to this writer. The manifest is the completion marker.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::Path,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: String,
    engine_version: String,
    model: String,
    platform: String,
    evidence: String,
    sha256: BTreeMap<String, String>,
}

fn digest(path: &Path) -> io::Result<String> {
    let mut h = Sha256::new();
    io::copy(&mut File::open(path)?, &mut h)?;
    Ok(format!("{:x}", h.finalize()))
}

pub fn start(dir: &Path, input: &[u8]) -> io::Result<()> {
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(dir)?;
    fs::write(dir.join("input.json"), input)
}

pub fn writer(dir: &Path, name: &str) -> io::Result<BufWriter<File>> {
    Ok(BufWriter::new(File::create_new(dir.join(name))?))
}

fn outputs(model: &str) -> io::Result<&'static [&'static str]> {
    match model {
        "sps-rl-v1" => Ok(&["input.json", "sweep.csv"]),
        "window-p1-v1" => Ok(&[
            "input.json",
            "sections.csv",
            "designs.csv",
            "field.csv",
            "waveforms.csv",
        ]),
        _ => Err(io::Error::other("unknown model")),
    }
}

pub fn finish(dir: &Path, model: &str) -> io::Result<()> {
    let mut sha256 = BTreeMap::new();
    for &name in outputs(model)? {
        sha256.insert(name.to_owned(), digest(&dir.join(name))?);
    }
    let m = Manifest {
        schema: "wl.run.v1".into(),
        engine_version: env!("CARGO_PKG_VERSION").into(),
        model: model.into(),
        platform: format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
        evidence: "simulation".into(),
        sha256,
    };
    let mut out = writer(dir, "manifest.tmp")?;
    serde_json::to_writer_pretty(&mut out, &m)?;
    writeln!(out)?;
    out.flush()?;
    drop(out);
    fs::rename(dir.join("manifest.tmp"), dir.join("manifest.json"))
}

/// Verify file consistency, not authorship or engineering correctness.
pub fn verify(dir: &Path) -> io::Result<()> {
    let m: Manifest = serde_json::from_reader(File::open(dir.join("manifest.json"))?)?;
    let files = outputs(&m.model)?;
    if m.schema != "wl.run.v1" || m.evidence != "simulation" || m.sha256.len() != files.len() {
        return Err(io::Error::other("invalid run manifest"));
    }
    for &name in files {
        if m.sha256.get(name) != Some(&digest(&dir.join(name))?) {
            return Err(io::Error::other(format!("checksum mismatch: {name}")));
        }
    }
    Ok(())
}
