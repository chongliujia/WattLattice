//! Steady and transient conduction in the AC winding window. The optional
//! equivalent core frame adds a distributed iron loss and material interfaces.
mod assembly;
mod local;
mod projection;
pub use local::{LocalLoss, LossCell};
/// Private to one immutable AC study. No trial shares its thermal state.
#[derive(Default)]
pub(crate) struct Workspace {
    solver: heat::Workspace,
    local: Option<local::Projection>,
}

use crate::ac;
pub(crate) use assembly::Frame;
pub use assembly::{AssemblySettings, CoreStats};
use serde::{Deserialize, Serialize};
use wl_solver::heat;

const MESH: &str = "交流场网格或绕组分区不一致";
const LOSS: &str = "热源映射与交流铜损不守恒";
const BUDGET: &str = "二维热场网格超出计算预算，请降低网格精度或谐波上限";
const FAILED: &str = "二维热场求解失败，请检查材料与换热条件";

/// Background fill and copper conductivity, with uniform cooling on the
/// four outside edges. AssemblySettings can override gap materials.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub copper_w_mk: f64,
    pub insulation_w_mk: f64,
    pub h_w_m2k: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            copper_w_mk: 385.,
            insulation_w_mk: 2.,
            h_w_m2k: 3000.,
        }
    }
}

impl Settings {
    pub fn check(self) -> Result<(), String> {
        for k in [self.copper_w_mk, self.insulation_w_mk] {
            if !(0.001..=10000.).contains(&k) {
                return Err("导热系数须在 0.001 至 10000 W/(m·K) 之间".into());
            }
        }
        if !(0.001..=1_000_000.).contains(&self.h_w_m2k) {
            return Err("边界换热系数须在 0.001 至 1000000 W/(m²·K) 之间".into());
        }
        Ok(())
    }
}

/// Material keys: filler, copper, turn insulation, layer insulation, ferrite.
#[derive(Debug, Clone, Serialize)]
pub struct Assembly {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local: Option<std::sync::Arc<LocalLoss>>,
    pub region: Vec<u8>,
    pub thickness_mm: f64,
    pub core_w: f64,
    pub peak_mt: f64,
    pub k_w_mk: [f64; 5],
    pub capacity_j_m3k: Option<[f64; 5]>,
    pub core: CoreStats,
}

#[derive(Debug, Serialize)]
pub struct Output {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assembly: Option<Assembly>,
    pub settings: Settings,
    pub ambient_c: f64,
    pub x_mm: Vec<f64>,
    pub y_mm: Vec<f64>,
    /// Nodal values, indexed by y * x_mm.len() + x.
    pub temperature_c: Vec<f64>,
    /// Cell averages, indexed by y * (x_mm.len() - 1) + x.
    pub source_w_cm3: Vec<f64>,
    /// Zero-based global turn index per cell, None for non-copper.
    pub turn: Vec<Option<usize>>,
    pub primary: Vec<bool>,
    pub turn_mean_c: Vec<f64>,
    pub turn_peak_c: Vec<f64>,
    pub turn_loss_w: Vec<f64>,
    /// Hottest copper node and a turn adjacent to that node.
    pub peak_c: f64,
    pub peak_x_mm: f64,
    pub peak_y_mm: f64,
    pub peak_turn: usize,
    pub copper_mean_c: f64,
    pub source_w: f64,
    /// Outward heat on the left, right, bottom and top edges, respectively.
    pub outward_w: [f64; 4],
    /// Rate of energy storage across all materials. Negative while cooling.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_w: Option<f64>,
    /// Energy above ambient across all materials.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stored_j: Option<f64>,
    pub balance_w: f64,
}

/// The old temperatures stay fixed through all electrical trials at a time step.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Advance<'a> {
    /// Nodal values in ascending y then x order. Empty starts at ambient.
    pub previous_c: &'a [f64],
    pub dt_s: f64,
    pub copper_j_m3k: f64,
    pub insulation_j_m3k: f64,
}

struct Overlap {
    from: usize,
    to: usize,
    fraction: f64,
}

/// A pair of ordered axes has at most n + m - 1 non-empty intersections.
/// Weight each by the fraction of the receiving interval that it covers.
fn overlaps(from: &[f64], to: &[f64]) -> Result<Vec<Overlap>, String> {
    for axis in [from, to] {
        if axis.len() < 2
            || axis[0] != 0.
            || !axis.windows(2).all(|p| p[1].is_finite() && p[0] < p[1])
        {
            return Err(MESH.into());
        }
    }
    if from.last() != to.last() {
        return Err(MESH.into());
    }
    let (mut i, mut j) = (0, 0);
    let mut pairs = Vec::with_capacity(from.len() + to.len());
    while i + 1 < from.len() && j + 1 < to.len() {
        let (a, b) = (from[i + 1], to[j + 1]);
        pairs.push(Overlap {
            from: i,
            to: j,
            fraction: (a.min(b) - from[i].max(to[j])) / (b - to[j]),
        });
        if a <= b {
            i += 1;
        }
        if b <= a {
            j += 1;
        }
    }
    Ok(pairs)
}

fn conserved(actual: f64, expected: f64) -> bool {
    expected.is_finite() && expected >= 0. && (actual - expected).abs() <= 1e-9 * expected.max(1.)
}

/// All harmonic meshes contain the same foil boundaries. Their skin-depth
/// refinements differ, so interpolating by cell number would move heat across
/// turns. Integrating the piecewise constant densities also preserves watts.
fn project(
    ac: &ac::Output,
    grid: &ac::Harmonic,
    progress: &mut dyn FnMut() -> bool,
) -> Result<Vec<f64>, String> {
    let mut source = vec![0.; grid.cells.len()];
    for h in &ac.harmonics {
        let x = overlaps(&h.x_mm, &grid.x_mm)?;
        let y = overlaps(&h.y_mm, &grid.y_mm)?;
        let (ns, nt) = (h.x_mm.len() - 1, grid.x_mm.len() - 1);
        let mut watts = vec![0.; grid.primary.len()];
        for v in y {
            if !progress() {
                return Err("求解已取消".into());
            }
            // mm² × mm / 1000 converts a cell volume to cm³.
            let scale = (grid.y_mm[v.to + 1] - grid.y_mm[v.to]) * ac.path_mm * 1e-3;
            for u in &x {
                let cell = &h.cells[v.from * ns + u.from];
                let dest = v.to * nt + u.to;
                if cell.turn != grid.cells[dest].turn {
                    return Err(MESH.into());
                }
                if let Some(t) = cell.turn {
                    if !cell.loss_w_cm3.is_finite() || cell.loss_w_cm3 < 0. {
                        return Err(LOSS.into());
                    }
                    let q = cell.loss_w_cm3 * u.fraction * v.fraction;
                    source[dest] += q;
                    *watts.get_mut(t).ok_or(MESH)? +=
                        q * scale * (grid.x_mm[u.to + 1] - grid.x_mm[u.to]);
                } else if cell.loss_w_cm3 != 0. {
                    return Err(LOSS.into());
                }
            }
        }
        if !conserved(watts.iter().sum(), h.loss_w)
            || !watts
                .iter()
                .zip(&h.turn_loss_w)
                .all(|(&w, &p)| conserved(w, p))
        {
            return Err(LOSS.into());
        }
    }
    Ok(source)
}

pub fn solve(
    ac: &ac::Output,
    settings: Settings,
    ambient_c: f64,
    progress: &mut dyn FnMut() -> bool,
) -> Result<Output, String> {
    solve_field(ac, settings, ambient_c, None, None, None, progress)
}

#[cfg(test)]
pub(crate) fn advance(
    ac: &ac::Output,
    settings: Settings,
    ambient_c: f64,
    step: Advance<'_>,
    progress: &mut dyn FnMut() -> bool,
) -> Result<Output, String> {
    solve_field(ac, settings, ambient_c, Some(step), None, None, progress)
}

pub(crate) fn solve_field(
    ac: &ac::Output,
    settings: Settings,
    ambient_c: f64,
    step: Option<Advance<'_>>,
    frame: Option<&Frame>,
    mut workspace: Option<&mut Workspace>,
    progress: &mut dyn FnMut() -> bool,
) -> Result<Output, String> {
    ac::HeatRequest {
        feedback: false,
        transient: None,
        assembly: None,
        settings,
        ambient_c,
    }
    .check()?;
    let grid = ac.harmonics.iter().max_by_key(|h| h.order).ok_or(MESH)?;
    let n = grid.primary.len();
    if !(1..=128).contains(&n) || !ac.path_mm.is_finite() || ac.path_mm <= 0. {
        return Err(MESH.into());
    }
    for h in &ac.harmonics {
        let (nx, ny) = (h.x_mm.len(), h.y_mm.len());
        if nx > 4096 || ny > 4096 || nx * ny > 150_000 {
            return Err(BUDGET.into());
        }
        if nx < 2
            || ny < 2
            || h.cells.len() != (nx - 1) * (ny - 1)
            || h.primary != grid.primary
            || h.turn_loss_w.len() != n
        {
            return Err(MESH.into());
        }
    }
    let source_w_cm3 = project(ac, grid, progress)?;
    let mut thermal = if let Some(frame) = frame {
        assembly::extend(grid, &source_w_cm3, ac.path_mm, frame)?
    } else {
        assembly::Grid {
            x_mm: grid.x_mm.clone(),
            y_mm: grid.y_mm.clone(),
            turn: grid.cells.iter().map(|c| c.turn).collect(),
            source_w_cm3,
            region: grid
                .cells
                .iter()
                .map(|c| u8::from(c.turn.is_some()))
                .collect(),
            thickness_mm: 0.,
        }
    };
    let local = if let Some(f) = frame.filter(|f| f.local.is_some()) {
        let cache = workspace.as_deref_mut().ok_or(MESH)?;
        Some(local::apply(
            f,
            &mut thermal,
            ac.path_mm,
            &mut cache.local,
            progress,
        )?)
    } else {
        None
    };
    let core_w = local
        .as_ref()
        .map_or_else(|| frame.map_or(0., |f| f.core_w), |l| l.total_w);
    let props = frame.map(|f| f.material).unwrap_or_default();
    let k_w_mk = [
        settings.insulation_w_mk,
        settings.copper_w_mk,
        props.turn_w_mk,
        props.layer_w_mk,
        props.core_w_mk,
    ];
    let capacity_j_m3k = step.map(|s| {
        [
            s.insulation_j_m3k,
            s.copper_j_m3k,
            props.turn_j_m3k,
            props.layer_j_m3k,
            props.density_kg_m3 * props.specific_j_kgk,
        ]
    });
    let material = |table: [f64; 5]| {
        thermal
            .region
            .iter()
            .map(|&i| table[usize::from(i)])
            .collect::<Vec<_>>()
    };
    let meters = |axis: &[f64]| axis.iter().map(|v| v * 1e-3).collect::<Vec<_>>();
    let problem = heat::Problem {
        x_m: &meters(&thermal.x_mm),
        y_m: &meters(&thermal.y_mm),
        k_w_mk: &material(k_w_mk),
        source_w_m3: &thermal
            .source_w_cm3
            .iter()
            .map(|q| q * 1e6)
            .collect::<Vec<_>>(),
        ambient_c,
        h_w_m2k: [settings.h_w_m2k; 4],
    };
    let capacity = capacity_j_m3k.map(material);
    let time = if let Some(s) = step {
        if !s.previous_c.is_empty() && s.previous_c.len() != thermal.x_mm.len() * thermal.y_mm.len()
        {
            return Err(MESH.into());
        }
        Some(heat::TimeStep {
            previous_c: s.previous_c,
            dt_s: s.dt_s,
            capacity_j_m3k: capacity.as_deref().unwrap(),
        })
    } else {
        None
    };
    let field = match (workspace, time) {
        (Some(cache), _) => cache.solver.solve(&problem, time, progress),
        (None, Some(t)) => heat::advance(&problem, t, progress),
        (None, None) => heat::solve(&problem, progress),
    }
    .map_err(|err| match err {
        heat::Error::Cancelled => "求解已取消",
        heat::Error::MeshTooLarge => BUDGET,
        _ => FAILED,
    })?;
    let length_m = ac.path_mm * 1e-3;
    let source_w = field.source_w_m * length_m;
    if !conserved(source_w, ac.loss_w + core_w) {
        return Err(LOSS.into());
    }
    let outward_w = field.outward_w_m.map(|q| q * length_m);
    let storage_w = field.storage.as_ref().map(|s| s.storage_w_m * length_m);
    let stored_j = field.storage.as_ref().map(|s| s.stored_j_m * length_m);
    let balance_w = source_w - outward_w.iter().sum::<f64>() - storage_w.unwrap_or_default();
    if !balance_w.is_finite() || stored_j.is_some_and(|e| !e.is_finite()) {
        return Err(FAILED.into());
    }
    let assembly = if let Some(frame) = frame {
        let core = assembly::core_stats(
            &thermal,
            &field.temperature_c,
            ambient_c,
            ac.path_mm,
            frame,
            step,
        )?;
        Some(Assembly {
            core,
            region: thermal.region,
            thickness_mm: thermal.thickness_mm,
            local,
            core_w,
            peak_mt: frame.peak_mt,
            k_w_mk,
            capacity_j_m3k,
        })
    } else {
        None
    };
    let turn = thermal.turn;
    let source_w_cm3 = thermal.source_w_cm3;
    let temperature_c = field.temperature_c;
    let nx = thermal.x_mm.len();
    let mut area = vec![0.; n];
    let mut turn_loss_w = vec![0.; n];
    let mut turn_mean_c = vec![0.; n];
    let mut turn_peak_c = vec![f64::NEG_INFINITY; n];
    let (mut peak, mut peak_turn, mut peak_c) = (0, 0, f64::NEG_INFINITY);
    for (cell, &id) in turn.iter().enumerate() {
        let Some(t) = id else { continue };
        let (x, y) = (cell % (nx - 1), cell / (nx - 1));
        let a = (thermal.x_mm[x + 1] - thermal.x_mm[x]) * (thermal.y_mm[y + 1] - thermal.y_mm[y]);
        area[t] += a;
        turn_loss_w[t] += source_w_cm3[cell] * a * ac.path_mm * 1e-3;
        // A Q1 field has extrema at corners and mean equal to their average.
        let i = y * nx + x;
        for j in [i, i + 1, i + nx, i + nx + 1] {
            let c = temperature_c[j];
            turn_mean_c[t] += 0.25 * a * c;
            turn_peak_c[t] = turn_peak_c[t].max(c);
            if c > peak_c {
                (peak, peak_turn, peak_c) = (j, t, c);
            }
        }
    }
    let copper_mean_c = turn_mean_c.iter().sum::<f64>() / area.iter().sum::<f64>();
    for (a, mean) in area.iter().zip(&mut turn_mean_c) {
        if *a <= 0. {
            return Err(MESH.into());
        }
        *mean /= a;
    }
    let peak_x_mm = thermal.x_mm[peak % nx];
    let peak_y_mm = thermal.y_mm[peak / nx];
    Ok(Output {
        assembly,
        settings,
        ambient_c,
        x_mm: thermal.x_mm,
        y_mm: thermal.y_mm,
        temperature_c,
        source_w_cm3,
        turn,
        primary: grid.primary.clone(),
        turn_mean_c,
        turn_peak_c,
        turn_loss_w,
        peak_c,
        peak_x_mm,
        peak_y_mm,
        peak_turn,
        copper_mean_c,
        source_w,
        outward_w,
        storage_w,
        stored_j,
        balance_w,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Two foils with dissimilar copper areas, both surrounded by insulation.
    fn sample() -> ac::Input {
        let mut a: ac::Input =
            serde_json::from_str(include_str!("../../../fixtures/ac/foil.json")).unwrap();
        a.settings.coupled = true;
        a.settings.resolution = 2;
        a.window["width_mm"] = json!(2.);
        a.window["height_mm"] = json!(2.);
        a.window["mesh_mm"] = json!(0.1);
        a.window["dab"]["vout_v"] = json!(800.);
        a.window["dab"]["external_uh"] = json!(5.);
        for (i, (turns, thickness)) in [(1, 0.25), (-1, 0.45)].into_iter().enumerate() {
            a.window["layers"][i] = json!({
                "turns":turns, "gap_before_mm":0.2, "thickness_mm":thickness,
                "height_mm":1.6, "bottom_mm":0.2
            });
        }
        a
    }

    #[test]
    fn nonmatching_grids_match_direct_rectangle_integrals_and_turn_totals() {
        let mut input = sample();
        input.heat = Some(Default::default());
        let ac = input.solve(|_, _| true).unwrap();
        let field = ac.heat.as_deref().unwrap();
        let bands = &ac.harmonics;
        assert_eq!(bands.len(), 3);
        assert_ne!(bands[0].x_mm, bands[2].x_mm);
        assert_ne!(bands[0].y_mm, bands[2].y_mm);
        assert_eq!(field.x_mm, bands[2].x_mm);
        assert_eq!(field.y_mm, bands[2].y_mm);
        assert!(conserved(field.source_w, ac.loss_w));
        assert!(field.balance_w.abs() <= 1e-7 * ac.loss_w);
        let nx = field.x_mm.len();
        assert_eq!(field.temperature_c.len(), nx * field.y_mm.len());
        // Independent all-pairs integration for a small mesh, with no use of
        // the two-pointer projection or either field's turn IDs.
        let width = |a: &[f64], b: &[f64]| (a[1].min(b[1]) - a[0].max(b[0])).max(0.);
        for (j, y) in field.y_mm.windows(2).enumerate() {
            for (i, x) in field.x_mm.windows(2).enumerate() {
                let mut integral = 0.;
                for h in bands {
                    for (v, b) in h.y_mm.windows(2).enumerate() {
                        for (u, a) in h.x_mm.windows(2).enumerate() {
                            let cell = &h.cells[v * (h.x_mm.len() - 1) + u];
                            integral += width(x, a) * width(y, b) * cell.loss_w_cm3;
                        }
                    }
                }
                let index = j * (nx - 1) + i;
                let q = field.source_w_cm3[index];
                assert!(conserved(q * (x[1] - x[0]) * (y[1] - y[0]), integral));
                if field.turn[index].is_none() {
                    assert_eq!(q, 0.);
                }
            }
        }
        for t in 0..2 {
            let loss = bands.iter().map(|h| h.turn_loss_w[t]).sum();
            assert!(conserved(field.turn_loss_w[t], loss));
            assert!(field.turn_mean_c[t] < field.turn_peak_c[t]);
        }
        let mean = (0.25 * field.turn_mean_c[0] + 0.45 * field.turn_mean_c[1]) / 0.70;
        assert!(conserved(field.copper_mean_c, mean));
        assert_eq!(field.peak_c, field.turn_peak_c[field.peak_turn]);
        let x = field
            .x_mm
            .iter()
            .position(|&x| x == field.peak_x_mm)
            .unwrap();
        let y = field
            .y_mm
            .iter()
            .position(|&y| y == field.peak_y_mm)
            .unwrap();
        assert_eq!(field.temperature_c[y * nx + x], field.peak_c);
    }

    #[test]
    fn transient_energy_matches_cell_integrals_and_restarts_from_the_old_field() {
        let mut input = sample();
        input.settings.dab = false;
        input.settings.coupled = false;
        input.settings.sine_rms_a = 8.;
        let ac = input.solve(|_, _| true).unwrap();
        let settings = Settings::default();
        let ambient = 30.;
        let step = Advance {
            dt_s: 0.02,
            previous_c: &[],
            copper_j_m3k: 3.45e6,
            insulation_j_m3k: 1.6e6,
        };
        let steady = solve(&ac, settings, ambient, &mut || true).unwrap();
        let json = serde_json::to_value(&steady).unwrap();
        assert!(json.get("storage_w").is_none() && json.get("stored_j").is_none());
        let mut previous = Vec::new();
        let mut previous_j = 0.;
        let mut previous_peak = ambient;
        for _ in 0..3 {
            let trial = Advance {
                previous_c: &previous,
                ..step
            };
            let field = advance(&ac, settings, ambient, trial, &mut || true).unwrap();
            // Integrate cell-centre temperatures independently from the
            // solver's node-capacity vector. The cell volumes are in mm³.
            let nx = field.x_mm.len();
            let mut energy = 0.;
            for (j, y) in field.y_mm.windows(2).enumerate() {
                for (i, x) in field.x_mm.windows(2).enumerate() {
                    let volume = (x[1] - x[0]) * (y[1] - y[0]) * ac.path_mm * 1e-9;
                    let capacity = if field.turn[j * (nx - 1) + i].is_some() {
                        3.45e6
                    } else {
                        1.6e6
                    };
                    let k = j * nx + i;
                    let centre = [k, k + 1, k + nx, k + nx + 1]
                        .iter()
                        .map(|&node| field.temperature_c[node])
                        .sum::<f64>()
                        / 4.;
                    energy += capacity * volume * (centre - ambient);
                }
            }
            assert!(field.peak_c > previous_peak && field.peak_c < steady.peak_c);
            assert!(conserved(field.stored_j.unwrap(), energy));
            assert!(conserved(
                field.storage_w.unwrap(),
                (energy - previous_j) / step.dt_s
            ));
            assert!(field.balance_w.abs() < 1e-8);
            assert!(conserved(
                field.outward_w.iter().sum::<f64>() + field.storage_w.unwrap(),
                ac.loss_w
            ));
            previous_peak = field.peak_c;
            previous_j = energy;
            previous = field.temperature_c;
        }
        let wrong = Advance {
            previous_c: &[ambient],
            ..step
        };
        assert_eq!(
            advance(&ac, settings, ambient, wrong, &mut || true).unwrap_err(),
            MESH
        );
        assert_eq!(
            advance(&ac, settings, ambient, step, &mut || false).unwrap_err(),
            "求解已取消"
        );
    }

    #[test]
    fn projection_rejects_shifted_turns_and_imbalanced_heat() {
        let mut ac = sample().solve(|_, _| true).unwrap();
        let run = |ac: &ac::Output| solve(ac, Settings::default(), 25., &mut || true);
        ac.harmonics.reverse();
        assert_eq!(run(&ac).unwrap().x_mm, ac.harmonics[0].x_mm);
        ac.loss_w *= 2.;
        assert_eq!(run(&ac).unwrap_err(), LOSS);
        ac.loss_w *= 0.5;
        ac.harmonics[1].turn_loss_w[0] += 1.;
        ac.harmonics[1].turn_loss_w[1] -= 1.;
        assert_eq!(run(&ac).unwrap_err(), LOSS);
        ac.harmonics[0].cells[0].turn = Some(0);
        assert_eq!(run(&ac).unwrap_err(), MESH);
    }

    #[test]
    fn positive_coefficients_cancellation_and_one_way_temperature_shift() {
        for value in [-1., 0., f64::NAN, f64::INFINITY] {
            let settings = Settings::default();
            for set in [
                Settings {
                    copper_w_mk: value,
                    ..settings
                },
                Settings {
                    insulation_w_mk: value,
                    ..settings
                },
                Settings {
                    h_w_m2k: value,
                    ..settings
                },
            ] {
                assert!(set.check().is_err());
            }
        }
        let mut input = sample();
        input.settings.dab = false;
        input.settings.coupled = false;
        input.heat = Some(Default::default());
        let err = input
            .solve(|order, mesh| (order, mesh) != (0, 1))
            .unwrap_err();
        assert_eq!(err, "求解已取消");
        let ac = input.solve(|_, _| true).unwrap();
        let settings = Settings::default();
        let cold = ac.heat.as_deref().unwrap();
        assert_eq!(
            solve(&ac, settings, 45., &mut || false).unwrap_err(),
            "求解已取消"
        );
        let hot = solve(&ac, settings, 45., &mut || true).unwrap();
        assert_eq!(cold.source_w_cm3, hot.source_w_cm3);
        assert!((hot.peak_c - cold.peak_c - 20.).abs() < 1e-10);
        assert!((hot.copper_mean_c - cold.copper_mean_c - 20.).abs() < 1e-10);
    }
}
