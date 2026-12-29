//! Map a fixed-voltage peak magnetic solution into a conservative core heat source.
use super::{assembly::Grid, projection, Frame, MESH};
use crate::core_fem;
use serde::Serialize;
use std::sync::Arc;

#[derive(Debug, Serialize)]
pub struct LossCell {
    pub ids: [usize; 3],
    pub b_mt: f64,
    pub specific_w_kg: f64,
    pub mass_kg: f64,
    pub loss_w: f64,
}

#[derive(Debug, Serialize)]
pub struct LocalLoss {
    /// Magnetic coordinates relative to the centre of the winding window.
    pub points_mm: Vec<[f64; 2]>,
    pub cells: Vec<LossCell>,
    pub min_mt: f64,
    pub max_mt: f64,
    /// Uniform-flux reference at Vin/(4 f N Ae), for comparison only.
    pub reference_w: f64,
    pub total_w: f64,
    /// Correction applied only on the equivalent rectangular thermal mesh.
    pub scale: f64,
    pub iterations: usize,
    pub residual_a: f64,
}

/// Fixed within a study. The winding load and conductivities never enter
/// the voltage-driven magnetic field. Do not cache any copper heat sources.
pub(super) struct Projection {
    input: core_fem::Input,
    mass_kg: f64,
    path_mm: f64,
    density_kg_m3: f64,
    x_mm: Vec<f64>,
    y_mm: Vec<f64>,
    core_sources: Vec<(usize, f64)>,
    report: Arc<LocalLoss>,
}

const BAD_LOSS: &str = "局部铁损积分与热框发热功率不一致";
const CANCELLED: &str = "求解已取消";

fn integrate(
    field: &core_fem::Output,
    frequency_hz: f64,
    mass_kg: f64,
) -> Result<(Vec<LossCell>, f64), String> {
    let min = field
        .cells
        .iter()
        .map(core_fem::Cell::magnitude)
        .fold(f64::INFINITY, f64::min);
    let max = field.max_core_mt;
    if min < 15. || max > 60. {
        return Err(format!(
            "局部磁密为 {min:.3} 至 {max:.3} mT，超出铁损模型的 15 至 60 mT 范围"
        ));
    }
    let mut area = 0.;
    let mut cells = Vec::with_capacity(field.cells.len());
    for t in &field.cells {
        if t.air {
            return Err(MESH.into());
        }
        let [a, b, c] = t.ids.map(|i| field.points_mm[i]);
        let twice_area = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
        if !twice_area.is_finite() || twice_area <= 0. {
            return Err(MESH.into());
        }
        area += twice_area;
        let b_mt = t.magnitude();
        let specific_w_kg = wl_materials::n87_specific_w_kg(frequency_hz, b_mt).ok_or(BAD_LOSS)?;
        // Constant stack depth and density. The supplied mass sets the
        // absolute mass while the triangle area determines its share.
        cells.push(LossCell {
            ids: t.ids,
            b_mt,
            specific_w_kg,
            mass_kg: twice_area,
            loss_w: 0.,
        });
    }
    let mut total = 0.;
    for c in &mut cells {
        c.mass_kg *= mass_kg / area;
        c.loss_w = c.mass_kg * c.specific_w_kg;
        total += c.loss_w;
    }
    if !total.is_finite() || total <= 0. {
        return Err(BAD_LOSS.into());
    }
    Ok((cells, total))
}

impl Projection {
    fn build(
        input: &core_fem::Input,
        frame: &Frame,
        grid: &Grid,
        path_mm: f64,
        progress: &mut dyn FnMut() -> bool,
    ) -> Result<Self, String> {
        if !progress() {
            return Err(CANCELLED.into());
        }
        let mut stopped = false;
        let result = input.solve_observed(|_| {
            stopped = !progress();
            !stopped
        });
        if stopped {
            return Err(CANCELLED.into());
        }
        let field = result?;
        let (cells, total_w) = integrate(&field, input.frequency_hz, frame.mass_kg)?;
        let specific: Vec<_> = cells.iter().map(|c| c.specific_w_kg).collect();
        let mapped = projection::project(input, &field, &specific, grid, progress)?;
        let density = frame.material.density_kg_m3;
        let nx = grid.x_mm.len() - 1;
        if mapped.len() != grid.region.len() {
            return Err(MESH.into());
        }
        let mut core_sources = Vec::new();
        let mut watts = 0.;
        for (i, (&region, &specific)) in grid.region.iter().zip(&mapped).enumerate() {
            if region != 4 {
                continue;
            }
            let (x, y) = (i % nx, i / nx);
            let volume = (grid.x_mm[x + 1] - grid.x_mm[x])
                * (grid.y_mm[y + 1] - grid.y_mm[y])
                * path_mm
                * 1e-3;
            let q = specific * density * 1e-6;
            if !q.is_finite() || q <= 0. {
                return Err(BAD_LOSS.into());
            }
            watts += volume * q;
            core_sources.push((i, q));
        }
        // The thermal rectangle preserves mass but distorts corner areas.
        // Preserve the integrated FEM watts, not the uniform reference.
        let scale = total_w / watts;
        if !scale.is_finite() || scale <= 0. {
            return Err(BAD_LOSS.into());
        }
        for (_, q) in &mut core_sources {
            *q *= scale;
        }
        let report = LocalLoss {
            min_mt: cells.iter().map(|c| c.b_mt).fold(f64::INFINITY, f64::min),
            max_mt: field.max_core_mt,
            points_mm: field.points_mm,
            cells,
            total_w,
            reference_w: frame.core_w,
            scale,
            iterations: field.iterations,
            residual_a: field.residual_a,
        };
        Ok(Self {
            input: input.clone(),
            mass_kg: frame.mass_kg,
            path_mm,
            density_kg_m3: density,
            x_mm: grid.x_mm.clone(),
            y_mm: grid.y_mm.clone(),
            core_sources,
            report: Arc::new(report),
        })
    }
}

pub(super) fn apply(
    frame: &Frame,
    grid: &mut Grid,
    path_mm: f64,
    cache: &mut Option<Projection>,
    progress: &mut dyn FnMut() -> bool,
) -> Result<Arc<LocalLoss>, String> {
    let input = frame.local.as_ref().ok_or(MESH)?;
    if cache.as_ref().is_none_or(|p| {
        p.input != *input
            || p.mass_kg != frame.mass_kg
            || p.path_mm != path_mm
            || p.density_kg_m3 != frame.material.density_kg_m3
            || p.x_mm != grid.x_mm
            || p.y_mm != grid.y_mm
    }) {
        *cache = Some(Projection::build(input, frame, grid, path_mm, progress)?);
    }
    let p = cache.as_ref().unwrap();
    for &(i, q) in &p.core_sources {
        if grid.region[i] != 4 {
            return Err(MESH.into());
        }
        grid.source_w_cm3[i] = q;
    }
    Ok(Arc::clone(&p.report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ac;

    fn sample() -> ac::Input {
        let mut input: ac::Input =
            serde_json::from_str(include_str!("../../../../fixtures/ac/local-loss.json")).unwrap();
        input.settings.max_order = 1;
        input.heat.as_mut().unwrap().transient = None;
        input
    }

    #[test]
    fn steady_local_power_is_conserved_in_both_meshes() {
        let input = sample();
        let out = input.solve(|_, _| true).unwrap();
        assert_eq!(out.schema, "wl.ac-foil-results.v6");
        let field = out.heat.as_ref().unwrap();
        let a = field.assembly.as_ref().unwrap();
        let l = a.local.as_ref().unwrap();
        let mass: f64 = l.cells.iter().map(|c| c.mass_kg).sum();
        assert!((mass - input.core.unwrap().mass_kg).abs() < 1e-9);
        assert!((l.total_w - 6.11296167).abs() < 1e-6);
        assert!((l.reference_w - 6.35509198).abs() < 1e-6);
        assert_eq!(a.core_w, l.total_w);
        let nx = field.x_mm.len() - 1;
        let mut power = 0.;
        let mut peak: f64 = 0.;
        for (id, &m) in a.region.iter().enumerate() {
            if m != 4 {
                continue;
            }
            let (x, y) = (id % nx, id / nx);
            let q = field.source_w_cm3[id];
            assert!(q > 0.);
            peak = peak.max(q);
            power += q
                * (field.x_mm[x + 1] - field.x_mm[x])
                * (field.y_mm[y + 1] - field.y_mm[y])
                * out.path_mm
                * 1e-3;
        }
        assert!((power - l.total_w).abs() < 1e-9);
        assert!(peak > 2. * l.total_w / (mass / 4850. * 1e6));
        assert!((field.outward_w.iter().sum::<f64>() - out.loss_w - l.total_w).abs() < 1e-5);
        assert!(a.core.storage_w.is_none());
    }

    #[test]
    fn nominal_flux_in_range_does_not_allow_local_extrapolation() {
        let mut input = sample();
        for area in [5200., 9000.] {
            input.core.as_mut().unwrap().area_mm2 = area;
            let err = input.solve(|_, _| true).unwrap_err();
            assert!(err.contains("局部磁密"), "{err}");
        }
        let geo = input.core.as_mut().unwrap().geometry.take().unwrap();
        assert!(input
            .solve(|_, _| true)
            .unwrap_err()
            .contains("必须同时提供"));
        input.core.as_mut().unwrap().geometry = Some(core_fem::Geometry { gap_mm: 0.1, ..geo });
        assert!(input.solve(|_, _| true).unwrap_err().contains("无气隙"));
    }

    #[test]
    fn cancellation_does_not_publish_a_partial_map_and_reuse_preserves_copper() {
        let case = sample();
        let spec = case.core.unwrap();
        let material = case.heat.unwrap().assembly.unwrap();
        let mut frame = Frame {
            material,
            mass_kg: spec.mass_kg,
            local: Some(core_fem::Input {
                geometry: spec.geometry.unwrap(),
                schema: "wl.core-fem.v1".into(),
                window_mm: [22., 100.],
                area_mm2: spec.area_mm2,
                turns: 20,
                volts: 800.,
                frequency_hz: 50000.,
                material: spec.material,
            }),
            peak_mt: 30.303,
            core_w: 6.355,
            layer_turns: vec![10, 10, 10],
        };
        let d = 20.;
        let mut g = Grid {
            x_mm: vec![0., d, d + 22., 2. * d + 22.],
            y_mm: vec![0., d, d + 100., 2. * d + 100.],
            region: vec![4, 4, 4, 4, 1, 4, 4, 4, 4],
            turn: vec![None; 9],
            source_w_cm3: vec![0.; 9],
            thickness_mm: d,
        };
        let mut cache = None;
        let mut count = 0;
        assert_eq!(
            apply(&frame, &mut g, 300., &mut cache, &mut || {
                count += 1;
                count < 3
            })
            .unwrap_err(),
            CANCELLED
        );
        assert!(cache.is_none() && g.source_w_cm3 == [0.; 9]);
        let first = apply(&frame, &mut g, 300., &mut cache, &mut || true).unwrap();
        let original = g.source_w_cm3[0];
        g.source_w_cm3.fill(42.);
        let second = apply(&frame, &mut g, 300., &mut cache, &mut || true).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(g.source_w_cm3[4], 42.);
        assert_eq!(g.source_w_cm3[0], original);
        frame.local.as_mut().unwrap().volts = 790.;
        let changed = apply(&frame, &mut g, 300., &mut cache, &mut || true).unwrap();
        assert!(!Arc::ptr_eq(&first, &changed));
        assert!(changed.total_w < first.total_w);
    }
}
