use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use wl_project::{bundle, Study};

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("wl-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(input: &str, dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wl-cli"))
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args(["run", input, "--out"])
        .arg(dir)
        .output()
        .unwrap()
}

#[test]
fn all_eight_dab_exceptions_and_manifest_integrity() {
    let tmp = Temp::new("sweep");
    let out = tmp.0.join("run");
    let fixture = "fixtures/dab/v1/case.json";
    let result = run(fixture, &out);
    assert!(result.status.success(), "{result:?}");
    bundle::verify(&out).unwrap();
    let file = out.join("sweep.csv");
    let data = fs::read_to_string(&file).unwrap();
    assert_eq!(data.lines().count(), 325);
    let mut cases = std::collections::HashSet::new();
    for line in data.lines().skip(1) {
        let row: Vec<_> = line.split(',').collect();
        assert_eq!(row.len(), 18);
        assert!(cases.insert(row[0]));
        let expected = match row[0] {
            "L08-S090-R00-V320-P100" => Some(261.5832),
            "L08-S090-R10-V320-P100" => Some(260.6420),
            "L12-S100-R00-V320-P100" => Some(266.6667),
            "L12-S100-R10-V320-P100" => Some(266.7969),
            "L12-S100-R20-V320-P100" => Some(266.9476),
            "L12-S110-R00-V320-P100" | "L12-S110-R10-V320-P100" | "L12-S110-R20-V320-P100" => {
                assert_eq!(row[7], "NO_PHASE_BRACKET");
                assert!(row[8..16].iter().all(|x| x.is_empty()));
                assert!(row[17].parse::<f64>().unwrap() < 100_000.);
                continue;
            }
            _ => None,
        };
        let value = |i: usize| row[i].parse::<f64>().unwrap();
        if let Some(peak) = expected {
            assert_eq!(row[7], "PEAK_LIMIT");
            assert!((value(12) - peak).abs() < 1e-4);
        } else {
            assert_eq!(row[7], "PASS");
            assert!(value(12) <= 260.);
        }
        assert!((value(10) - value(6) * 1000.).abs() < 1e-5);
        assert!(value(14).abs() < 1e-5 && value(15).abs() < 1e-5);
    }
    let stdout = String::from_utf8(result.stdout).unwrap();
    for stat in ["PASS: 316", "PEAK_LIMIT: 5", "NO_PHASE_BRACKET: 3"] {
        assert!(stdout.contains(stat));
    }
    assert!(!run(fixture, &out).status.success());
    fs::write(file, "tampered").unwrap();
    assert!(bundle::verify(&out).is_err());
}

#[test]
fn study_rejects_unknown_units_and_overlaps_before_writing() {
    let json = include_str!("../../../fixtures/mft/v1/design.json");
    assert!(serde_json::from_str::<Study>(&json.replace("mesh_mm", "mesh_m")).is_err());
    let tmp = Temp::new("invalid");
    let file = tmp.0.join("bad.json");
    fs::write(&file, json.replace("-1,", "-2,")).unwrap();
    let out = tmp.0.join("out");
    assert!(!run(file.to_str().unwrap(), &out).status.success());
    assert!(!out.exists());
}

#[test]
fn transformer_feeds_dab_and_no_waveform_is_invented() {
    let tmp = Temp::new("mft");
    let file = tmp.0.join("test.json");
    let json = include_str!("../../../fixtures/mft/v1/design.json");
    fs::write(&file, json.replace("\"mesh_mm\": 0.5", "\"mesh_mm\": 1.0")).unwrap();
    let out = tmp.0.join("run");
    assert!(run(file.to_str().unwrap(), &out).status.success());
    bundle::verify(&out).unwrap();
    let designs = fs::read_to_string(out.join("designs.csv")).unwrap();
    let statuses: Vec<_> = designs
        .lines()
        .skip(1)
        .map(|line| {
            let row: Vec<_> = line.split(',').collect();
            assert_eq!(row.len(), 13);
            assert_eq!(row[2], row[5]);
            row[6]
        })
        .collect();
    assert_eq!(
        statuses,
        [
            "PEAK_LIMIT",
            "PASS",
            "PASS",
            "PASS",
            "PASS",
            "PEAK_LIMIT",
            "NO_PHASE_BRACKET"
        ]
    );
    let traces = fs::read_to_string(out.join("waveforms.csv")).unwrap();
    assert_eq!(traces.lines().count(), 1 + 6 * 257);
    assert!(!traces.lines().any(|line| line.starts_with("6,")));
}
