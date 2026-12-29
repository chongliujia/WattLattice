use arrow_array::{cast::AsArray, types::Float64Type, Array};
use arrow_schema::Schema;
use parquet::{arrow::ArrowWriter, file::properties::WriterProperties};
use serde_json::json;
use std::{
    fs::{self, File},
    io::ErrorKind,
    sync::Arc,
};
use tempfile::tempdir;
use wl_data::{batch, read_parquet, schema, validate_batch, write_parquet, RecordBatch, SCHEMA};
use wl_studio::{
    ac,
    circuit::{
        self,
        sweep::{Charge, Input},
    },
};

fn case() -> Input {
    let mut window: serde_json::Value =
        serde_json::from_str(include_str!("../../../fixtures/mft/v1/design.json")).unwrap();
    window["secondary_offsets_mm"] = json!([0]);
    Input {
        schema: "wl.dab-sweep.v1".into(),
        circuit: circuit::Input {
            schema: "wl.circuit.v1".into(),
            graph: Default::default(),
            window,
        },
        vin_v: vec![800.],
        vout_v: vec![320.],
        frequency_khz: vec![50.],
        demand: vec![100., 120., 180.],
        charge: None,
        foil: None,
    }
}

#[test]
fn parquet_roundtrip_keeps_units_nulls_booleans_and_order() {
    let input = case();
    let out = input.solve(|_, _| true).unwrap();
    let data = batch(&input, &out).unwrap();
    let temp = tempdir().unwrap();
    let path = temp.path().join("工况.parquet");
    write_parquet(&path, &data).unwrap();
    assert_eq!(
        write_parquet(&path, &data).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    // PyArrow's ParquetFile.read() exposes top-level schema metadata via
    // the footer. The embedded Arrow IPC schema alone is insufficient.
    {
        let reader = parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(
            File::open(&path).unwrap(),
        )
        .unwrap();
        let footer = reader
            .metadata()
            .file_metadata()
            .key_value_metadata()
            .unwrap();
        assert!(footer
            .iter()
            .any(|pair| { pair.key == "wl.schema" && pair.value.as_deref() == Some(SCHEMA) }));
    }
    let restored = read_parquet(&path).unwrap();
    validate_batch(&input, &restored).unwrap();
    assert_eq!(data, restored);
    assert_eq!(data.num_columns(), 44);
    assert_eq!(data.schema().metadata()["wl.schema"], SCHEMA);
    assert_eq!(
        data.schema()
            .field_with_name("leakage_uh")
            .unwrap()
            .metadata()["unit"],
        "µH"
    );
    let col = |n: &str| data.column_by_name(n).unwrap();
    let statuses = col("status").as_string::<i32>();
    assert_eq!(
        statuses.iter().flatten().collect::<Vec<_>>(),
        ["PASS", "PEAK_LIMIT", "NO_PHASE_BRACKET"]
    );
    for key in [
        "peak_a",
        "pin_w",
        "margin_a",
        "zvs_primary_a",
        "zvs_overlap",
    ] {
        assert_eq!(col(key).null_count(), 1);
        assert!(col(key).is_null(2));
    }
    for key in [
        "requested_phase_deg",
        "dead_ns",
        "foil_status",
        "foil_copper_w",
    ] {
        assert_eq!(col(key).null_count(), 3);
    }
    assert!(col("zvs_primary_ok").as_boolean().value(0));
    assert_eq!(
        col("rms_a").as_primitive::<Float64Type>().value(0),
        out.rows[0].rms_a.unwrap()
    );
    assert!(col("p90_w").is_valid(2));
    fs::write(&path, b"PAR1truncated").unwrap();
    assert!(read_parquet(&path).is_err());
}

#[test]
fn multigroup_signed_phases_keep_zero_and_negative_power() {
    let mut input = case();
    input.circuit.graph.manual_phase = true;
    input.vin_v.push(795.);
    input.vout_v.push(290.);
    input.frequency_khz.push(35.);
    input.demand = vec![-90., -10., 0., 90.];
    input.charge = Some(Charge {
        primary_pf: 120.,
        secondary_pf: 200.,
        dead_ns: 60.,
    });
    let out = input.solve(|_, _| true).unwrap();
    let data = batch(&input, &out).unwrap();
    let temp = tempdir().unwrap();
    let path = temp.path().join("blocks.parquet");
    let props = WriterProperties::builder()
        .set_max_row_group_size(7)
        .build();
    let mut writer =
        ArrowWriter::try_new(File::create_new(&path).unwrap(), data.schema(), Some(props)).unwrap();
    writer.write(&data).unwrap();
    writer.close().unwrap();
    let restored = read_parquet(&path).unwrap();
    assert_eq!(restored, data);
    validate_batch(&input, &restored).unwrap();
    let col = |n: &str| {
        data.column_by_name(n)
            .unwrap()
            .as_primitive::<Float64Type>()
    };
    assert_eq!(col("target_kw").null_count(), 32);
    assert_eq!(col("requested_phase_deg").null_count(), 0);
    assert_eq!(col("requested_phase_deg").value(2), 0.);
    assert!(col("pout_w").value(1) < 0.);
    assert_eq!(col("dead_ns").value(31), 60.);
    input.demand.reverse();
    assert!(validate_batch(&input, &restored).is_err());
}

#[test]
fn foil_comparison_distinguishes_unreachable_from_unrequested() {
    let mut input = case();
    input.circuit.window["width_mm"] = json!(2.);
    input.circuit.window["height_mm"] = json!(2.);
    input.circuit.window["mesh_mm"] = json!(0.1);
    for (i, n) in [1, -1].iter().enumerate() {
        input.circuit.window["layers"][i] =
            json!({"turns":n,"gap_before_mm":0.2,"thickness_mm":0.3,"height_mm":2.,"bottom_mm":0.});
    }
    input.circuit.graph.parts[2].value = 5.;
    input.circuit.graph.parts[3].value = 12.;
    input.vout_v = vec![800.];
    input.demand = vec![40., 1000.];
    input.foil = Some(ac::Settings {
        coupled: true,
        resolution: 2,
        ..Default::default()
    });
    let out = input.solve(|_, _| true).unwrap();
    let data = batch(&input, &out).unwrap();
    let temp = tempdir().unwrap();
    let path = temp.path().join("foil.parquet");
    write_parquet(&path, &data).unwrap();
    assert_eq!(read_parquet(&path).unwrap(), data);
    let status = data
        .column_by_name("foil_status")
        .unwrap()
        .as_string::<i32>();
    assert_eq!(status.value(0), "BAND_LIMITED");
    assert_eq!(status.value(1), "UNREACHABLE");
    let watts = data
        .column_by_name("foil_copper_w")
        .unwrap()
        .as_primitive::<Float64Type>();
    assert_eq!(watts.value(0), out.rows[0].foil.unwrap().copper_w);
    assert!(watts.is_null(1));
    assert!(data
        .column_by_name("peak_limit_sensitive")
        .unwrap()
        .is_null(1));
}

#[test]
fn stale_invalid_and_partial_results_are_rejected() {
    let input = case();
    let out = input.solve(|_, _| true).unwrap();
    let good = batch(&input, &out).unwrap();
    let mut stale = input.clone();
    stale.circuit.graph.parts[2].value = 0.5;
    assert!(batch(&stale, &out).is_err());
    let mut stale = input.clone();
    stale.circuit.window["dab"]["peak_limit_a"] = json!(240.);
    assert!(validate_batch(&stale, &good).is_err());
    for change in [
        (|o: &mut circuit::sweep::Output| o.rows.swap(0, 1)) as fn(&mut circuit::sweep::Output),
        |o| o.rows[1].zvs = None,
        |o| o.source = "measurement".into(),
        |o| o.rows[1].status = "PASS".into(),
        |o| o.rows[0].rms_a = Some(f64::NAN),
        |o| o.rows[0].pout_w = Some(0.),
        |o| o.rows[2].peak_a = Some(0.),
        |o| o.rows.truncate(1),
    ] {
        let mut bad = out.clone();
        change(&mut bad);
        assert!(batch(&input, &bad).is_err());
    }
    // Parquet can represent the data without units. The archive contract cannot.
    let temp = tempdir().unwrap();
    let path = temp.path().join("unknown-units.parquet");
    let mut fields = schema().fields().to_vec();
    let j = schema().index_of("peak_a").unwrap();
    fields[j] = Arc::new(fields[j].as_ref().clone().with_metadata(Default::default()));
    let missing = Arc::new(Schema::new_with_metadata(
        fields,
        schema().metadata().clone(),
    ));
    let stripped = RecordBatch::try_new(missing.clone(), good.columns().to_vec()).unwrap();
    assert!(write_parquet(&path, &stripped).is_err());
    let mut writer = ArrowWriter::try_new(File::create_new(&path).unwrap(), missing, None).unwrap();
    writer.write(&stripped).unwrap();
    writer.close().unwrap();
    assert!(read_parquet(&path).is_err());
}

#[test]
fn full_grid_preserves_repeated_coordinates_at_block_boundaries() {
    let mut input = case();
    let axis = |start: f64| (0..8).map(|i| start + f64::from(i)).collect();
    input.vin_v = axis(800.);
    input.vout_v = axis(320.);
    input.frequency_khz = axis(40.);
    input.demand = axis(35.);
    let out = input.solve(|_, _| true).unwrap();
    let data = batch(&input, &out).unwrap();
    assert_eq!(data.num_rows(), circuit::sweep::MAX_POINTS);
    let temp = tempdir().unwrap();
    let path = temp.path().join("full.parquet");
    write_parquet(&path, &data).unwrap();
    let loaded = read_parquet(&path).unwrap();
    assert_eq!(loaded, data);
    assert!(validate_batch(&input, &loaded.slice(0, 4095)).is_err());
    let mut mixed = out.clone();
    mixed.rows.swap(0, 512);
    assert!(batch(&input, &mixed).is_err());
}
