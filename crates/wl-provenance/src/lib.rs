//! Completion manifests for local simulation runs. Checksums detect file
//! inconsistencies. They do not identify the author or validate a model.
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub const MANIFEST: &str = "manifest.json";
const SCHEMA: &str = "wl.dataset-run.v1";
const MANIFEST_LIMIT: u64 = 64 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub engine: String,
    pub version: String,
    pub git_commit: Option<String>,
    pub git_dirty: Option<bool>,
    pub source_sha256: String,
    pub rustc: String,
    pub target: String,
}

impl Build {
    fn current() -> Self {
        Self {
            engine: "wl-studio".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            git_commit: option_env!("WL_COMMIT").map(str::to_owned),
            git_dirty: option_env!("WL_DIRTY").and_then(|s| s.parse().ok()),
            source_sha256: env!("WL_SOURCE_SHA256").into(),
            rustc: env!("WL_RUSTC").into(),
            target: env!("WL_TARGET").into(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FileInfo {
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest<T> {
    pub schema: String,
    pub run_id: String,
    pub created_ms: i64,
    pub build: Build,
    pub evidence: String,
    pub visibility: String,
    pub license: String,
    pub study: T,
    pub files: BTreeMap<String, FileInfo>,
}

pub fn invalid(reason: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason.into())
}

/// Open only bounded ordinary files. Never follow a payload name from a manifest.
fn open_file(path: &Path, limit: u64) -> io::Result<File> {
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(invalid(format!(
            "Expected a regular file of at most {limit} bytes: {}",
            path.display()
        )));
    }
    File::open(path)
}

pub fn read_file(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    open_file(path, limit)?
        .take(limit.saturating_add(1))
        .read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(invalid("File exceeds size limit"));
    }
    Ok(data)
}

fn inventory(dir: &Path, files: &[(&str, u64)]) -> io::Result<BTreeMap<String, FileInfo>> {
    let mut map = BTreeMap::new();
    for &(name, limit) in files {
        if name.is_empty()
            || matches!(name, "." | ".." | MANIFEST | "manifest.tmp")
            || name.contains(['/', '\\', ':'])
            || map.contains_key(name)
        {
            return Err(invalid("Invalid artifact name"));
        }
        let mut h = Sha256::new();
        let bytes = io::copy(
            &mut open_file(&dir.join(name), limit)?.take(limit.saturating_add(1)),
            &mut h,
        )?;
        if bytes == 0 || bytes > limit {
            return Err(invalid(format!("Invalid file size for {name}")));
        }
        map.insert(
            name.to_string(),
            FileInfo {
                bytes,
                sha256: format!("{:x}", h.finalize()),
            },
        );
    }
    Ok(map)
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Call with a freshly reserved directory. The final rename is the completion
/// marker used by recovery. A crashed or failed writer cannot publish a partial run.
pub fn seal<T: Serialize>(
    dir: &Path,
    id: &str,
    study: T,
    files: &[(&str, u64)],
) -> io::Result<(Manifest<T>, String)> {
    let created_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_millis()
        .try_into()
        .map_err(io::Error::other)?;
    let manifest = Manifest {
        schema: SCHEMA.into(),
        run_id: id.to_owned(),
        created_ms,
        build: Build::current(),
        evidence: "simulation".into(),
        visibility: "private".into(),
        license: "unspecified".into(),
        study,
        files: inventory(dir, files)?,
    };
    let mut bytes = serde_json::to_vec_pretty(&manifest)?;
    bytes.push(b'\n');
    if bytes.len() as u64 > MANIFEST_LIMIT || id.is_empty() {
        return Err(invalid("Invalid manifest size or run ID"));
    }
    let path = dir.join(MANIFEST);
    let tmp = dir.join("manifest.tmp");
    if path.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let mut out = File::create_new(&tmp)?;
    out.write_all(&bytes)?;
    out.sync_all()?;
    drop(out);
    fs::rename(tmp, path)?;
    Ok((manifest, digest(&bytes)))
}

/// Only verify the fixed list of required files supplied by the schema owner.
pub fn verify<T: DeserializeOwned>(
    dir: &Path,
    files: &[(&str, u64)],
) -> io::Result<(Manifest<T>, String)> {
    let bytes = read_file(&dir.join(MANIFEST), MANIFEST_LIMIT)?;
    let m: Manifest<T> = serde_json::from_slice(&bytes)?;
    if m.schema != SCHEMA
        || m.run_id.is_empty()
        || m.created_ms <= 0
        || m.evidence != "simulation"
        || m.visibility != "private"
        || m.license != "unspecified"
        || m.build.engine != "wl-studio"
        || m.build.version.is_empty()
        || m.build.target.is_empty()
        || m.build.rustc.is_empty()
        || m.build.source_sha256.len() != 64
        || !m.build.source_sha256.bytes().all(|c| c.is_ascii_hexdigit())
        || m.files.len() != files.len()
    {
        return Err(invalid("Invalid simulation manifest"));
    }
    for (name, info) in inventory(dir, files)? {
        if m.files.get(&name) != Some(&info) {
            return Err(invalid(format!("Checksum or size mismatch: {name}")));
        }
    }
    Ok((m, digest(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completed_run_is_immutable_and_checked_against_a_fixed_inventory() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let files = [("input.json", 8)];
        assert!(seal(dir, "run", 1, &files).is_err());
        assert!(!dir.join(MANIFEST).exists());
        fs::write(dir.join("input.json"), b"1234").unwrap();
        assert!(seal(dir, "run", 1, &[("../bad", 8)]).is_err());
        let (_, digest) = seal(dir, "run", 1, &files).unwrap();
        let (m, got) = verify::<u32>(dir, &files).unwrap();
        assert_eq!(digest, got);
        assert_eq!(m.study, 1);
        assert_eq!(m.build.source_sha256.len(), 64);
        assert!(seal(dir, "run", 2, &files).is_err());
        assert_eq!(verify::<u32>(dir, &files).unwrap().1, digest);
        fs::write(dir.join("input.json"), b"4321").unwrap();
        assert!(verify::<u32>(dir, &files).is_err());
    }
}
