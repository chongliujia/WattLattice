//! Versioned table invariants. Physics and the convergence of the FEM solve
//! are checked by replay, not by the storage layer.
use super::{invalid, schema};
use arrow_array::{
    cast::AsArray,
    types::{Float64Type, UInt32Type},
    Array, RecordBatch,
};
use arrow_schema::DataType;
use std::io;
use wl_project::Study;
use wl_studio::circuit::sweep::{Input, MAX_POINTS};

const SOLUTION: &[&str] = &[
    "phase_deg",
    "peak_a",
    "margin_a",
    "rms_a",
    "pout_w",
    "pin_w",
    "zvs_primary_a",
    "zvs_secondary_a",
    "zvs_primary_min_a",
    "zvs_secondary_min_a",
    "zvs_primary_ok",
    "zvs_secondary_ok",
    "zvs_overlap",
];
const FOIL: &[&str] = &[
    "foil_phase_deg",
    "foil_peak_a",
    "foil_rms_a",
    "foil_copper_w",
    "foil_pin_w",
    "foil_pout_w",
    "foil_external_w",
    "foil_balance_w",
    "peak_limit_sensitive",
];

// Only constructed after checking every column's name, type and nullability.
struct Row<'a>(&'a RecordBatch, usize);
impl Row<'_> {
    fn column(&self, name: &str) -> &dyn Array {
        self.0
            .column_by_name(name)
            .expect("checked schema")
            .as_ref()
    }
    fn valid(&self, name: &str) -> bool {
        self.column(name).is_valid(self.1)
    }
    fn number(&self, name: &str) -> f64 {
        self.column(name)
            .as_primitive::<Float64Type>()
            .value(self.1)
    }
    fn optional(&self, name: &str) -> Option<f64> {
        self.valid(name).then(|| self.number(name))
    }
    fn unsigned(&self, name: &str) -> Option<u32> {
        self.valid(name)
            .then(|| self.column(name).as_primitive::<UInt32Type>().value(self.1))
    }
    fn text(&self, name: &str) -> &str {
        self.column(name).as_string::<i32>().value(self.1)
    }
    fn group(&self, names: &[&str], present: bool) -> bool {
        names.iter().all(|name| self.valid(name) == present)
    }
    fn at_target(&self, name: &str) -> bool {
        let target = self.number("target_kw") * 1e3;
        (self.number(name) - target).abs() <= (1e-12 * target).max(1e-9)
    }

    fn consistent(&self) -> bool {
        let manual = self.text("mode") == "PHASE";
        let solved = self.text("status") != "NO_PHASE_BRACKET";
        let limit = self.number("peak_limit_a");
        if self.unsigned("row_index") != Some(self.1 as u32)
            || self.text("source") != "simulation"
            || !matches!(self.text("mode"), "PHASE" | "POWER")
            || self.valid("requested_phase_deg") != manual
            || self.valid("target_kw") == manual
            || !self.group(SOLUTION, solved)
            || (manual && !solved)
            || self.number("ratio") <= 0.
            || self.number("leakage_uh") <= 0.
            || self.number("series_uh") < self.number("leakage_uh")
            || self.number("resistance_mohm") < 0.
            || limit <= 0.
        {
            return false;
        }
        if solved {
            let peak = self.number("peak_a");
            let phase = self.number("phase_deg");
            let status = if peak > limit { "PEAK_LIMIT" } else { "PASS" };
            if self.text("status") != status
                || self.number("margin_a") != limit - peak
                || peak < 0.
                || self.number("rms_a") < 0.
                || self.number("zvs_primary_min_a") < 0.
                || self.number("zvs_secondary_min_a") < 0.
                || !(-90.0..=90.).contains(&phase)
                || (manual && (phase - self.number("requested_phase_deg")).abs() > 1e-12)
                || (!manual && (phase < 0. || !self.at_target("pout_w")))
            {
                return false;
            }
        }

        // The harmonic point can exist even if the fixed-parameter model
        // has no bracket, and vice versa.
        let foil = self.valid("foil_status");
        let expected = if foil {
            "wl.dab-sweep-results.v2"
        } else {
            "wl.dab-sweep-results.v1"
        };
        if self.text("schema") != expected
            || !self.group(&["temperature_c", "max_order"], foil)
            || (manual && foil)
        {
            return false;
        }
        if !foil || self.text("foil_status") == "UNREACHABLE" {
            return self.group(FOIL, false);
        }
        let status = if self.number("foil_peak_a") > limit {
            "BAND_PEAK_LIMIT"
        } else {
            "BAND_LIMITED"
        };
        self.group(FOIL, true)
            && self.text("foil_status") == status
            && self.number("foil_peak_a") >= 0.
            && self.number("foil_rms_a") >= 0.
            && self.number("foil_copper_w") >= 0.
            && self.number("foil_external_w") >= 0.
            && (0.0..=90.).contains(&self.number("foil_phase_deg"))
            && self.at_target("foil_pout_w")
    }
}

pub(super) fn table(data: &RecordBatch) -> io::Result<()> {
    if data.schema() != schema() || !(1..=MAX_POINTS).contains(&data.num_rows()) {
        return Err(invalid("unexpected sweep table schema, units or row count"));
    }
    for (field, column) in schema().fields().iter().zip(data.columns()) {
        if (!field.is_nullable() && column.null_count() > 0)
            || (field.data_type() == &DataType::Float64
                && column
                    .as_primitive::<Float64Type>()
                    .iter()
                    .flatten()
                    .any(|x| !x.is_finite()))
        {
            return Err(invalid(format!("invalid values in {}", field.name())));
        }
    }
    for i in 0..data.num_rows() {
        if !Row(data, i).consistent() {
            return Err(invalid(format!("inconsistent sweep values at row {i}")));
        }
    }
    Ok(())
}

/// Check the entire ordered Cartesian product, including missed targets.
/// This does not solve the FEM or independently establish physical accuracy.
pub fn validate_batch(input: &Input, data: &RecordBatch) -> io::Result<()> {
    let count = input
        .validate()
        .map_err(|_| invalid("invalid DAB sweep input"))?;
    if data.num_rows() != count {
        return Err(invalid("incomplete or extra sweep rows"));
    }
    table(data)?;
    let study: Study = serde_json::from_value(input.circuit.window.clone()).map_err(invalid)?;
    study.validate().map_err(invalid)?;
    let Study::Window(t) = study else {
        return Err(invalid("expected transformer window"));
    };
    let ratio = t.sections(0.).map_err(invalid)?.ratio;
    let op = t
        .dab
        .ok_or_else(|| invalid("missing DAB operating point"))?;
    if op.external_uh != 0.
        || op.resistance_mohm != 0.
        || t.secondary_offsets_mm != [0.]
        || t.path_mm[1..] != [0., 0.]
    {
        return Err(invalid("unsupported DAB transformer window"));
    }
    let (external, resistance) = input
        .circuit
        .graph
        .dab_series(ratio)
        .map_err(|_| invalid("invalid DAB impedance"))?;
    let leakage = Row(data, 0).number("leakage_uh");
    let series = external + leakage;
    let manual = input.circuit.graph.manual_phase;
    let demand = if manual {
        "requested_phase_deg"
    } else {
        "target_kw"
    };
    let n = input.demand.len();
    let nf = n * input.frequency_khz.len();
    let nv = nf * input.vout_v.len();
    for i in 0..count {
        let r = Row(data, i);
        if (r.text("mode") == "PHASE") != manual
            || r.number("vin_v") != input.vin_v[i / nv]
            || r.number("vout_v") != input.vout_v[i / nf % input.vout_v.len()]
            || r.number("frequency_khz") != input.frequency_khz[i / n % input.frequency_khz.len()]
            || r.number(demand) != input.demand[i % n]
            || r.number("peak_limit_a") != op.peak_limit_a
            || r.number("ratio") != ratio
            || r.number("leakage_uh") != leakage
            // Referred L may be summed in a different order on the two bridges.
            || (r.number("series_uh") - series).abs() > 4. * f64::EPSILON * series
            || r.number("resistance_mohm") != resistance
            || r.optional("primary_pf") != input.charge.map(|q| q.primary_pf)
            || r.optional("secondary_pf") != input.charge.map(|q| q.secondary_pf)
            || r.optional("dead_ns") != input.charge.map(|q| q.dead_ns)
            || r.optional("temperature_c") != input.foil.map(|f| f.temperature_c)
            || r.unsigned("max_order") != input.foil.map(|f| f.max_order)
        {
            return Err(invalid(format!("sweep does not match input at row {i}")));
        }
    }
    Ok(())
}
