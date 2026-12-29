//! Typed DAB operating points shared by the desktop, CLI and offline readers.
//! One table per sweep, with nulls for unrequested or unsolved quantities.
mod validate;

use arrow_array::{ArrayRef, BooleanArray, Float64Array, StringArray, UInt32Array};
use arrow_schema::{DataType, Field, Schema, SchemaRef};
use arrow_select::concat::concat_batches;
use parquet::{
    arrow::{arrow_reader::ParquetRecordBatchReaderBuilder, ArrowWriter},
    basic::Compression,
    file::{metadata::KeyValue, properties::WriterProperties},
};
use std::{
    fs::File,
    io::{self, Error, ErrorKind},
    path::Path,
    sync::{Arc, OnceLock},
};
use wl_studio::circuit::sweep::{Input, Output, MAX_POINTS};

pub use arrow_array::RecordBatch;
pub use validate::validate_batch;

pub const SCHEMA: &str = "wl.dab-sweep-table.v1";

fn invalid(e: impl ToString) -> Error {
    Error::new(ErrorKind::InvalidData, e.to_string())
}

fn field(name: &str, kind: DataType, unit: &str, nullable: bool) -> Field {
    let f = Field::new(name, kind, nullable);
    if unit.is_empty() {
        f
    } else {
        f.with_metadata([("unit".into(), unit.into())].into())
    }
}

// Keep the schema and projection together. Swapping two adjacent floating
// point columns would otherwise silently attach values to the wrong units.
macro_rules! columns {
    ($s:ident, $i:ident, $r:ident; $($name:literal, $kind:ident, $unit:literal, $nullable:literal => $value:expr;)+) => {
        pub fn schema() -> SchemaRef {
            static SCHEMA_REF: OnceLock<SchemaRef> = OnceLock::new();
            SCHEMA_REF.get_or_init(|| Arc::new(Schema::new_with_metadata(
                vec![$(field($name, DataType::$kind, $unit, $nullable)),+],
                [("wl.schema".into(), SCHEMA.into())].into(),
            ))).clone()
        }
        fn project($s: &Output) -> Vec<ArrayRef> {
            vec![$(Arc::new(<columns!(@array $kind)>::from_iter(
                $s.rows.iter().enumerate().map(|($i, $r)| $value)
            ))),+]
        }
    };
    (@array Float64) => { Float64Array };
    (@array UInt32) => { UInt32Array };
    (@array Boolean) => { BooleanArray };
    (@array Utf8) => { StringArray };
}

columns!(s, _i, _r;
    "row_index", UInt32, "1", false => Some(_i as u32);
    "schema", Utf8, "", false => Some(s.schema.as_str());
    "source", Utf8, "", false => Some(s.source.as_str());
    "mode", Utf8, "", false => Some(if s.manual_phase { "PHASE" } else { "POWER" });
    "vin_v", Float64, "V", false => Some(_r.vin_v);
    "vout_v", Float64, "V", false => Some(_r.vout_v);
    "frequency_khz", Float64, "kHz", false => Some(_r.frequency_khz);
    "target_kw", Float64, "kW", true => (!s.manual_phase).then_some(_r.demand);
    "requested_phase_deg", Float64, "deg", true => s.manual_phase.then_some(_r.demand);
    "ratio", Float64, "1", false => Some(s.ratio);
    "leakage_uh", Float64, "µH", false => Some(s.leakage_uh);
    "series_uh", Float64, "µH", false => Some(s.series_uh);
    "resistance_mohm", Float64, "mΩ", false => Some(s.resistance_mohm);
    "peak_limit_a", Float64, "A", false => Some(s.peak_limit_a);
    "status", Utf8, "", false => Some(_r.status.as_str());
    "phase_deg", Float64, "deg", true => _r.phase_deg;
    "peak_a", Float64, "A", true => _r.peak_a;
    "margin_a", Float64, "A", true => _r.peak_a.map(|p| s.peak_limit_a - p);
    "rms_a", Float64, "A", true => _r.rms_a;
    "pout_w", Float64, "W", true => _r.pout_w;
    "pin_w", Float64, "W", true => _r.pin_w;
    "p90_w", Float64, "W", false => Some(_r.p90_w);
    "primary_pf", Float64, "pF", true => s.charge.map(|c| c.primary_pf);
    "secondary_pf", Float64, "pF", true => s.charge.map(|c| c.secondary_pf);
    "dead_ns", Float64, "ns", true => s.charge.map(|c| c.dead_ns);
    "zvs_primary_a", Float64, "A", true => _r.zvs.map(|z| z.primary_a);
    "zvs_secondary_a", Float64, "A", true => _r.zvs.map(|z| z.secondary_a);
    "zvs_primary_min_a", Float64, "A", true => _r.zvs.map(|z| z.primary_min_a);
    "zvs_secondary_min_a", Float64, "A", true => _r.zvs.map(|z| z.secondary_min_a);
    "zvs_primary_ok", Boolean, "", true => _r.zvs.map(|z| z.primary_ok);
    "zvs_secondary_ok", Boolean, "", true => _r.zvs.map(|z| z.secondary_ok);
    "zvs_overlap", Boolean, "", true => _r.zvs.map(|z| z.overlap);
    "temperature_c", Float64, "°C", true => s.foil.map(|f| f.temperature_c);
    "max_order", UInt32, "1", true => s.foil.map(|f| f.max_order);
    "foil_status", Utf8, "", true => s.foil.map(|_| match _r.foil {
        None => "UNREACHABLE",
        Some(p) if p.peak_a > s.peak_limit_a => "BAND_PEAK_LIMIT",
        Some(_) => "BAND_LIMITED",
    });
    "foil_phase_deg", Float64, "deg", true => _r.foil.map(|p| p.phase_deg);
    "foil_peak_a", Float64, "A", true => _r.foil.map(|p| p.peak_a);
    "foil_rms_a", Float64, "A", true => _r.foil.map(|p| p.rms_a);
    "foil_copper_w", Float64, "W", true => _r.foil.map(|p| p.copper_w);
    "foil_pin_w", Float64, "W", true => _r.foil.map(|p| p.pin_w);
    "foil_pout_w", Float64, "W", true => _r.foil.map(|p| p.pout_w);
    "foil_external_w", Float64, "W", true => _r.foil.map(|p| p.external_w);
    "foil_balance_w", Float64, "W", true => _r.foil.map(|p| p.balance_w);
    "peak_limit_sensitive", Boolean, "", true => _r.foil.map(|p| p.peak_limit_sensitive);
);

/// Build the fixed v1 table for either SPS alone or SPS with a foil comparison.
pub fn batch(input: &Input, output: &Output) -> io::Result<RecordBatch> {
    if output.manual_phase != input.circuit.graph.manual_phase
        || output.foil != input.foil
        || output.charge != input.charge
        || !(1..=MAX_POINTS).contains(&output.rows.len())
    {
        return Err(invalid(
            "sweep mode, settings or row count do not match input",
        ));
    }
    let table = RecordBatch::try_new(schema(), project(output)).map_err(invalid)?;
    validate_batch(input, &table)?;
    Ok(table)
}

/// Create a complete Parquet file without overwriting an existing archive.
pub fn write_parquet(path: &Path, data: &RecordBatch) -> io::Result<()> {
    validate::table(data)?;
    let props = WriterProperties::builder()
        // Some readers only propagate top-level Parquet key-values to the
        // loaded table, even if the IPC schema also carries this identifier.
        .set_key_value_metadata(Some(vec![KeyValue::new(
            "wl.schema".into(),
            SCHEMA.to_owned(),
        )]))
        .set_compression(Compression::SNAPPY)
        .build();
    let file = File::create_new(path)?;
    let mut writer = ArrowWriter::try_new(&file, schema(), Some(props)).map_err(Error::other)?;
    writer.write(data).map_err(Error::other)?;
    writer.close().map_err(Error::other)?;
    file.sync_all()
}

/// Read ordered row groups as one bounded sweep. For an external archive,
/// also use validate_batch to check the table against its saved input.
pub fn read_parquet(path: &Path) -> io::Result<RecordBatch> {
    let builder = ParquetRecordBatchReaderBuilder::try_new(File::open(path)?).map_err(invalid)?;
    let count = builder.metadata().file_metadata().num_rows();
    if !(1..=MAX_POINTS as i64).contains(&count) || builder.schema() != &schema() {
        return Err(invalid("unexpected sweep table schema, units or row count"));
    }
    let reader = builder
        .with_batch_size(MAX_POINTS)
        .build()
        .map_err(invalid)?;
    let mut groups = Vec::new();
    let mut total = 0;
    for data in reader {
        let data = data.map_err(invalid)?;
        total += data.num_rows();
        if total > count as usize {
            return Err(invalid("too many Parquet rows"));
        }
        groups.push(data);
    }
    if total != count as usize {
        return Err(invalid("incomplete Parquet sweep"));
    }
    let table = concat_batches(&schema(), &groups).map_err(invalid)?;
    validate::table(&table)?;
    Ok(table)
}
