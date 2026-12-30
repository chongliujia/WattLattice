//! Single interior-window study for the native and browser workbenches.
//! Reuses the project schema, meshing, FEM, screening and sampling of wl-cli.
pub mod ac;
pub mod adaptive;
pub mod cad;
pub mod circuit;
pub mod core_fem;
pub mod heat;
#[cfg(not(target_arch = "wasm32"))]
pub mod reference;
pub mod spectrum;
pub mod sst;
mod sst_cycle;
pub mod sst_detail;
pub use ac::sst_field;
pub mod thermal;
pub mod winding;
use serde::Serialize;
use wl_physics::Dab;
use wl_project::Study;
use wl_solver::dab::{waveform, Target};

#[derive(Debug, Serialize)]
pub struct Outcome {
    pub leakage_uh: f64,
    pub coarse_uh: f64,
    pub ratio: f64,
    pub series_uh: f64,
    pub status: &'static str,
    pub phase_deg: Option<f64>,
    pub peak_a: Option<f64>,
    pub rms_a: Option<f64>,
    pub pout_w: Option<f64>,
    pub p0_w: Option<f64>,
    pub p90_w: Option<f64>,
    pub trace: Vec<(f64, f64)>,
    pub field: Vec<f64>,
    pub x_mm: Vec<f64>,
    pub y_mm: Vec<f64>,
    pub coarse_elements: usize,
    pub energy_error: f64,
}

pub fn solve(bytes: &[u8]) -> Result<Outcome, String> {
    solve_with_progress(bytes, |_| {})
}

#[derive(Clone, Copy, Debug)]
pub enum WindowStage {
    Coarse,
    Fine {
        coarse_elements: usize,
    },
    Circuit {
        fine_elements: usize,
        leakage_uh: f64,
    },
}

/// Axes of the assembled window. Each (i, j) cell is split along the
/// diagonal connecting (x[i], y[j]) to (x[i + 1], y[j + 1]).
#[derive(Debug, Clone, Serialize)]
pub struct WindowMesh {
    pub fine: bool,
    pub x_mm: Vec<f64>,
    pub y_mm: Vec<f64>,
}

pub fn solve_with_progress(
    bytes: &[u8],
    mut entering: impl FnMut(WindowStage),
) -> Result<Outcome, String> {
    solve_window(
        bytes,
        |stage| {
            entering(stage);
            true
        },
        |_, _, _| true,
    )
}

fn millimetres(points: &[f64]) -> Vec<f64> {
    points.iter().map(|p| p * 1e3).collect()
}

/// Capture both material-aligned meshes before FEM assembly. Either callback
/// can stop the solve by returning false. Untraced runs skip copying the axes.
pub fn solve_traced(
    bytes: &[u8],
    entering: impl FnMut(WindowStage) -> bool,
    mut mesh: impl FnMut(WindowMesh) -> bool,
) -> Result<Outcome, String> {
    solve_window(bytes, entering, |fine, x, y| {
        mesh(WindowMesh {
            fine,
            x_mm: millimetres(x),
            y_mm: millimetres(y),
        })
    })
}

fn solve_window(
    bytes: &[u8],
    mut entering: impl FnMut(WindowStage) -> bool,
    mesh: impl FnMut(bool, &[f64], &[f64]) -> bool,
) -> Result<Outcome, String> {
    let study: Study = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    study.validate().map_err(|e| e.to_string())?;
    let Study::Window(t) = &study else {
        return Err("expected a window study".into());
    };
    // Study::validate checks both polarities, all layer positions and total ampere-turns.
    if t.secondary_offsets_mm != [0.0] || t.path_mm[1..] != [0.0, 0.0] {
        return Err("expected one interior section without a secondary shift".into());
    }
    let op = t.dab.as_ref().ok_or("missing DAB operating point")?;
    let shape = t.sections(0.0).map_err(|e| e.to_string())?;
    let (_, length, window) = &shape.slices[0];
    if !entering(WindowStage::Coarse) {
        return Err(wl_analysis::Error::Cancelled.to_string());
    }
    let section = wl_analysis::section_traced(
        window,
        t.mesh_mm * 1e-3,
        |coarse_elements| entering(WindowStage::Fine { coarse_elements }),
        mesh,
    )
    .map_err(|e| e.to_string())?;
    let f = section.field;
    let leakage_uh = length * f.leakage_h_per_m * 1e6;
    if !entering(WindowStage::Circuit {
        fine_elements: 2 * (f.x_m.len() - 1) * (f.y_m.len() - 1),
        leakage_uh,
    }) {
        return Err(wl_analysis::Error::Cancelled.to_string());
    }
    let series_uh = leakage_uh + op.external_uh;
    let c = Dab {
        vin_v: op.vin_v,
        vout_v: op.vout_v,
        ratio: shape.ratio,
        frequency_hz: op.frequency_hz,
        series_h: series_uh * 1e-6,
        series_ohm: op.resistance_mohm * 1e-3,
    };
    let (status, target) =
        wl_analysis::screen(c, op.target_w, op.peak_limit_a).map_err(|e| e.to_string())?;
    let mut result = Outcome {
        leakage_uh,
        coarse_uh: length * section.coarse_h_per_m * 1e6,
        ratio: shape.ratio,
        series_uh,
        status,
        phase_deg: None,
        peak_a: None,
        rms_a: None,
        pout_w: None,
        p0_w: None,
        p90_w: None,
        trace: vec![],
        field: Vec::with_capacity((f.x_m.len() - 1) * (f.y_m.len() - 1)),
        x_mm: millimetres(&f.x_m),
        y_mm: millimetres(&f.y_m),
        coarse_elements: section.coarse_elements,
        energy_error: f.energy_error,
    };
    // Cell RMS over the two equal-area triangles, in microtesla (1 A primary).
    for y in 0..f.y_m.len() - 1 {
        for x in 0..f.x_m.len() - 1 {
            let b2: f64 = f.flux(x, y).iter().flatten().map(|v| v * v).sum();
            result.field.push((0.5 * b2).sqrt() * 1e6);
        }
    }
    match target {
        Target::Solved(p) => {
            result.phase_deg = Some(p.phase_rad.to_degrees());
            result.peak_a = Some(p.peak_a);
            result.rms_a = Some(p.rms_a);
            result.pout_w = Some(p.pout_w);
            result.trace = waveform(c, &p)
                .into_iter()
                .map(|(t, i)| (t * 1e6, i))
                .collect();
        }
        Target::NoBracket {
            at_zero_w,
            at_ninety_w,
        } => {
            result.p0_w = Some(at_zero_w);
            result.p90_w = Some(at_ninety_w);
        }
    }
    Ok(result)
}

/// Serialize one converged operating point and its thermal history together.
/// Both the native UI and the engine use this format.
#[derive(Serialize)]
pub struct ThermalReport<'a> {
    #[serde(flatten)]
    pub thermal: &'a thermal::Output,
    pub ac: &'a ac::Output,
}

/// Allow for the part and wire arrays in a saved schematic.
pub const REQUEST_LIMIT: usize = 256 * 1024;

/// Single JSON protocol for the native executable and WebAssembly.
pub fn evaluate(input: &[u8]) -> Vec<u8> {
    let request = || -> Result<Vec<u8>, String> {
        if input.len() > REQUEST_LIMIT {
            return Err("request too large".into());
        }
        let v: serde_json::Value = serde_json::from_slice(input).map_err(|e| e.to_string())?;
        if matches!(
            v["schema"].as_str(),
            Some("wl.sst-events.v1" | "wl.sst-field.v1")
        ) {
            return sst_detail::evaluate(v);
        }
        if v["schema"] == "wl.sst.v1" {
            let request: sst::Input = serde_json::from_value(v).map_err(|e| e.to_string())?;
            return serde_json::to_vec(&request.solve(|_, _| true)?).map_err(|e| e.to_string());
        }
        if v["schema"] == "wl.circuit.v1" {
            let request: circuit::Input = serde_json::from_value(v).map_err(|e| e.to_string())?;
            return serde_json::to_vec(&request.solve(|_| true)?).map_err(|e| e.to_string());
        }
        if v["schema"] == "wl.dab-sweep.v1" {
            let request: circuit::sweep::Input =
                serde_json::from_value(v).map_err(|e| e.to_string())?;
            return serde_json::to_vec(&request.solve(|_, _| true)?).map_err(|e| e.to_string());
        }
        if v["schema"] == "wl.electrothermal.v1" {
            let request: thermal::Input = serde_json::from_value(v).map_err(|e| e.to_string())?;
            let (thermal, ac) = request.solve(|_, _, _, _| true)?;
            return serde_json::to_vec(&ThermalReport {
                thermal: &thermal,
                ac: &ac,
            })
            .map_err(|e| e.to_string());
        }
        if v["schema"] == "wl.ac-foil.v1" {
            let request: ac::Input = serde_json::from_value(v).map_err(|e| e.to_string())?;
            return serde_json::to_vec(&request.solve(|_, _| true)?).map_err(|e| e.to_string());
        }
        if v["schema"] == "wl.core-fem.v1" {
            let request: core_fem::Input = serde_json::from_value(v).map_err(|e| e.to_string())?;
            serde_json::to_vec(&request.solve()?).map_err(|e| e.to_string())
        } else if v["schema"] == "wl.core.v1" {
            let core = serde_json::from_value(v).map_err(|e| e.to_string())?;
            serde_json::to_vec(&wl_materials::evaluate(&core)?).map_err(|e| e.to_string())
        } else {
            serde_json::to_vec(&solve(input)?).map_err(|e| e.to_string())
        }
    };
    request().unwrap_or_else(|message| {
        serde_json::json!({"error":message})
            .to_string()
            .into_bytes()
    })
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use std::cell::RefCell;
    thread_local! {
        static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }

    // One worker owns one instance. JS copies input after reserve and reads
    // output only after solve. No host pointer is ever dereferenced by Rust.
    // SAFETY: the wl_studio_* symbol names are unique in this standalone module.
    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub extern "C" fn wl_studio_reserve(length: usize) -> usize {
        if !(1..=super::REQUEST_LIMIT).contains(&length) {
            return 0;
        }
        BUFFER.with_borrow_mut(|buf| {
            buf.resize(length, 0);
            buf.as_mut_ptr() as usize
        })
    }

    // SAFETY: unique export in this module.
    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub extern "C" fn wl_studio_solve() -> usize {
        BUFFER.with_borrow_mut(|buf| {
            *buf = super::evaluate(buf);
            buf.len()
        })
    }

    // SAFETY: unique export in this module.
    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub extern "C" fn wl_studio_output() -> usize {
        BUFFER.with_borrow(|buf| buf.as_ptr() as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn case() -> Value {
        let mut v: Value =
            serde_json::from_str(include_str!("../../../fixtures/mft/v1/design.json")).unwrap();
        v["secondary_offsets_mm"] = json!([0]);
        v
    }
    #[test]
    fn traced_meshes_match_the_coarse_and_fine_systems() {
        let mut input = case();
        let bytes = serde_json::to_vec(&input).unwrap();
        let mut meshes = vec![];
        let mut stages = vec![];
        let r = solve_traced(
            &bytes,
            |stage| {
                stages.push(stage);
                true
            },
            |mesh| {
                meshes.push(mesh);
                true
            },
        )
        .unwrap();
        assert_eq!(
            serde_json::to_vec(&r).unwrap(),
            serde_json::to_vec(&solve(&bytes).unwrap()).unwrap()
        );
        assert!(matches!(
            stages.as_slice(),
            [
                WindowStage::Coarse,
                WindowStage::Fine { coarse_elements: 4600 },
                WindowStage::Circuit { fine_elements: 17600, leakage_uh },
            ] if *leakage_uh == r.leakage_uh
        ));
        assert_eq!(meshes.len(), 2);
        assert!(!meshes[0].fine && meshes[1].fine);
        input["mesh_mm"] = json!(2. * input["mesh_mm"].as_f64().unwrap());
        let (coarse_x, coarse_y) = cad::window_grid(&serde_json::to_vec(&input).unwrap()).unwrap();
        assert_eq!(meshes[0].x_mm, coarse_x);
        assert_eq!(meshes[0].y_mm, coarse_y);
        assert_eq!(meshes[1].x_mm, r.x_mm);
        assert_eq!(meshes[1].y_mm, r.y_mm);
    }

    #[test]
    fn cancelling_at_any_window_event_stops_later_callbacks() {
        use std::cell::Cell;
        let mut input = case();
        input["mesh_mm"] = json!(2.5);
        let bytes = serde_json::to_vec(&input).unwrap();
        for stop in 0..5 {
            let next = Cell::new(0);
            let proceed = |index| {
                assert_eq!(index, next.get());
                next.set(index + 1);
                index != stop
            };
            let result = solve_traced(
                &bytes,
                |stage| {
                    proceed(match stage {
                        WindowStage::Coarse => 0,
                        WindowStage::Fine { .. } => 2,
                        WindowStage::Circuit { .. } => 4,
                    })
                },
                |mesh| proceed(if mesh.fine { 3 } else { 1 }),
            );
            assert_eq!(result.unwrap_err(), "求解已取消");
            assert_eq!(next.get(), stop + 1);
        }
    }

    #[test]
    fn reference_and_refusal() {
        let mut v = case();
        let r = solve(v.to_string().as_bytes()).unwrap();
        assert!((r.leakage_uh - 8.474238502382383).abs() < 1e-9);
        assert_eq!(r.status, "PASS");
        assert_eq!(r.field.len(), 8800);
        assert_eq!(r.coarse_elements, 4600);
        assert_eq!(r.trace.len(), 257);
        v["layers"][1]["gap_before_mm"] = json!(5);
        let r = solve(v.to_string().as_bytes()).unwrap();
        assert_eq!(r.status, "NO_PHASE_BRACKET");
        assert!(r.peak_a.is_none() && r.trace.is_empty() && r.p90_w.is_some());
        v["layers"][1]["gap_before_mm"] = json!(15);
        assert!(solve(v.to_string().as_bytes()).is_err());
    }
}
