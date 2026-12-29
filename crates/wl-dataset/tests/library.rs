use std::fs;
use wl_dataset::{archive, inspect, list, reindex, replay, verify, Input};

fn fixture() -> Input {
    serde_json::from_str(include_str!("../../../fixtures/dab/v1/operating.json")).unwrap()
}

#[test]
fn archive_replay_recovery_and_relocation_preserve_all_cases() {
    let sandbox = tempfile::tempdir().unwrap();
    let root = sandbox.path().join("变压器研究.wldata");
    assert!(list(&root).unwrap().is_empty() && !root.exists());
    let input = fixture();
    let out = input.solve(|_, _| true).unwrap();
    let first = archive(&root, &input, &out).unwrap();
    assert_eq!(
        (
            first.rows,
            first.passed,
            first.peak_limit,
            first.unreachable
        ),
        (270, 143, 94, 33)
    );
    let second = archive(&root, &input, &out).unwrap();
    assert_ne!(first.id, second.id);
    assert_eq!(first.input_sha256, second.input_sha256);
    assert_ne!(first.manifest_sha256, second.manifest_sha256);
    assert_eq!(list(&root).unwrap().len(), 2);
    let runs = root.join("runs");
    fs::create_dir(runs.join("run-interrupted")).unwrap();
    fs::write(runs.join("run-interrupted/manifest.tmp"), b"{").unwrap();
    fs::remove_file(root.join("catalog.sqlite")).unwrap();
    assert!(list(&root).is_err());
    assert_eq!(reindex(&root).unwrap().len(), 2);
    let moved = sandbox.path().join("moved.wldata");
    fs::rename(root, &moved).unwrap();
    assert_eq!(verify(&moved, &first.id).unwrap(), first);
    assert_eq!(replay(&moved, &second.id).unwrap(), second);
    let portable = sandbox.path().join("portable");
    fs::rename(moved.join("runs").join(&first.id), &portable).unwrap();
    assert_eq!(inspect(&portable).unwrap(), first);
    assert!(verify(&moved, &first.id).is_err());
    assert_eq!(reindex(&moved).unwrap(), vec![second]);
}

#[test]
fn failed_rebuild_is_atomic_and_a_modified_manifest_is_detected() {
    let root = tempfile::tempdir().unwrap();
    let input = fixture();
    let out = input.solve(|_, _| true).unwrap();
    let run = archive(root.path(), &input, &out).unwrap();
    let dir = root.path().join("runs").join(&run.id);
    let path = dir.join("manifest.json");
    let original = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{original}\n")).unwrap();
    assert!(verify(root.path(), &run.id)
        .unwrap_err()
        .to_string()
        .contains("catalog"));
    fs::write(&path, original).unwrap();
    let input_path = dir.join("input.json");
    fs::write(input_path, b"{}").unwrap();
    assert!(inspect(&dir).is_err());
    assert!(reindex(root.path()).is_err());
    assert_eq!(list(root.path()).unwrap(), vec![run]);
    assert!(verify(root.path(), "../../bad").is_err());
}

#[test]
fn replay_is_separate_from_structural_verification() {
    let dir = tempfile::tempdir().unwrap();
    let input = fixture();
    let mut output = input.solve(|_, _| true).unwrap();
    // Simulate an engine with a different numerical result but the same table contract.
    output.rows[0].rms_a = Some(output.rows[0].rms_a.unwrap() + 0.125);
    let run = archive(dir.path(), &input, &output).unwrap();
    assert!(verify(dir.path(), &run.id).is_ok());
    let error = replay(dir.path(), &run.id).unwrap_err().to_string();
    assert!(error.contains("row 0, rms_a"), "{error}");
}

#[test]
fn mismatched_snapshot_creates_no_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("new.wldata");
    let mut input = fixture();
    let result = input.solve(|_, _| true).unwrap();
    input.frequency_khz[0] += 0.1;
    assert!(archive(&root, &input, &result).is_err());
    assert!(!root.exists());
}

#[cfg(unix)]
#[test]
fn a_symlink_is_not_a_run_payload_even_with_identical_bytes() {
    let root = tempfile::tempdir().unwrap();
    let case = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/dab/v1/operating.json");
    let run = wl_dataset::create(root.path(), &case).unwrap();
    let file = root
        .path()
        .join("runs")
        .join(&run.id)
        .join("points.parquet");
    let target = root.path().join("original.parquet");
    fs::rename(&file, &target).unwrap();
    std::os::unix::fs::symlink(target, file).unwrap();
    assert!(verify(root.path(), &run.id).is_err());
    assert!(reindex(root.path()).is_err());
}

#[test]
fn browsing_an_empty_catalog_does_not_initialize_it() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("catalog.sqlite");
    fs::write(&file, []).unwrap();
    assert!(list(root.path()).is_err());
    assert_eq!(file.metadata().unwrap().len(), 0);
    assert!(!root.path().join("runs").exists());
}

#[test]
fn missing_catalog_and_broken_run_cannot_publish_an_empty_library() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let input = fixture();
    let out = input.solve(|_, _| true).unwrap();
    let good = archive(root, &input, &out).unwrap();
    let damaged = archive(root, &input, &out).unwrap();
    let runs = root.join("runs");
    let path = runs.join(&damaged.id).join("input.json");
    let original = fs::read(&path).unwrap();
    fs::write(&path, b"{}").unwrap();
    fs::remove_file(root.join("catalog.sqlite")).unwrap();

    assert!(reindex(root).is_err());
    assert!(list(root).is_err());
    assert!(archive(root, &input, &out).is_err());
    assert_eq!(fs::read_dir(&runs).unwrap().count(), 2);
    assert_eq!(inspect(&runs.join(&good.id)).unwrap(), good);

    fs::write(&path, original).unwrap();
    let third = archive(root, &input, &out).unwrap();
    let restored = list(root).unwrap();
    assert_eq!(restored.len(), 3);
    for run in [good, damaged, third] {
        assert!(restored.contains(&run));
    }
}

#[test]
fn manifest_records_the_active_zvs_screen_even_without_charge_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let mut input = fixture();
    for mode in ["polarity", "charge"] {
        let out = input.solve(|_, _| true).unwrap();
        let run = archive(dir.path(), &input, &out).unwrap();
        let manifest = dir.path().join("runs").join(&run.id).join("manifest.json");
        let data: serde_json::Value = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
        assert_eq!(data["study"]["zvs_mode"], mode);
        assert_eq!(replay(dir.path(), &run.id).unwrap(), run);
        input.charge = Some(wl_studio::circuit::sweep::Charge {
            primary_pf: 300.,
            secondary_pf: 400.,
            dead_ns: 150.,
        });
    }
}
