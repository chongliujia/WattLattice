//! Extend the winding mesh by a ferrite ring with the prescribed mass.
//! Sharing the perimeter nodes enforces perfect thermal contact. The same
//! axial extrusion is used for the ring, winding and dielectric volumes.
use super::{Advance, BUDGET, FAILED, MESH};
use crate::ac;
use serde::{Deserialize, Serialize};

const FRAME_ERROR: &str = "等效磁芯框尺寸或热源无效";
const WALL_CELLS: usize = 8;
const FILL: u8 = 0;
const COPPER: u8 = 1;
const TURN_GAP: u8 = 2;
const LAYER_GAP: u8 = 3;
const CORE: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AssemblySettings {
    pub core_w_mk: f64,
    pub density_kg_m3: f64,
    pub specific_j_kgk: f64,
    pub turn_w_mk: f64,
    pub turn_j_m3k: f64,
    pub layer_w_mk: f64,
    pub layer_j_m3k: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub local_loss: bool,
}

impl Default for AssemblySettings {
    fn default() -> Self {
        Self {
            core_w_mk: 5.,
            density_kg_m3: 4850.,
            specific_j_kgk: 700.,
            turn_w_mk: 2.,
            turn_j_m3k: 1.3e6,
            layer_w_mk: 3.,
            layer_j_m3k: 1.5e6,
            local_loss: false,
        }
    }
}

impl AssemblySettings {
    pub fn check(self) -> Result<(), String> {
        if !(1.0..=30000.).contains(&self.density_kg_m3) {
            return Err("磁芯密度须在 1 至 30000 kg/m³ 之间".into());
        }
        if !(1.0..=10000.).contains(&self.specific_j_kgk) {
            return Err("磁芯比热须在 1 至 10000 J/(kg·K) 之间".into());
        }
        for k in [self.core_w_mk, self.turn_w_mk, self.layer_w_mk] {
            if !(0.001..=10000.).contains(&k) {
                return Err("导热系数须在 0.001 至 10000 W/(m·K) 之间".into());
            }
        }
        for cv in [self.turn_j_m3k, self.layer_j_m3k] {
            if !(1e3..=1e8).contains(&cv) {
                return Err("体积热容须在 0.001 至 100 MJ/(m³·K) 之间".into());
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct CoreStats {
    pub mean_c: f64,
    pub peak_c: f64,
    pub peak_x_mm: f64,
    pub peak_y_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_w: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stored_j: Option<f64>,
}

#[derive(Debug)]
pub(crate) struct Frame {
    pub material: AssemblySettings,
    pub local: Option<crate::core_fem::Input>,
    pub mass_kg: f64,
    pub core_w: f64,
    pub peak_mt: f64,
    /// Unsigned turn counts in the original winding layer order.
    pub layer_turns: Vec<usize>,
}

pub(super) struct Grid {
    pub x_mm: Vec<f64>,
    pub y_mm: Vec<f64>,
    pub turn: Vec<Option<usize>>,
    pub source_w_cm3: Vec<f64>,
    pub region: Vec<u8>,
    pub thickness_mm: f64,
}

fn axis(window: &[f64], d: f64) -> Result<Vec<f64>, String> {
    let pitch = d / WALL_CELLS as f64;
    let mut nodes = Vec::with_capacity(window.len() + 2 * WALL_CELLS);
    nodes.extend((0..WALL_CELLS).map(|i| pitch * i as f64));
    nodes.extend(window.iter().map(|&x| x + d));
    let end = *nodes.last().unwrap();
    nodes.extend((1..=WALL_CELLS).map(|i| end + pitch * i as f64));
    if !nodes.windows(2).all(|p| p[0] < p[1] && p[1].is_finite()) {
        return Err(FRAME_ERROR.into());
    }
    Ok(nodes)
}

pub(super) fn extend(
    grid: &ac::Harmonic,
    source: &[f64],
    path_mm: f64,
    frame: &Frame,
) -> Result<Grid, String> {
    frame.material.check()?;
    let (nx, ny) = (grid.x_mm.len(), grid.y_mm.len());
    if nx > 4096 || ny > 4096 || (nx + 2 * WALL_CELLS) * (ny + 2 * WALL_CELLS) > 150_000 {
        return Err(BUDGET.into());
    }
    if nx < 2
        || ny < 2
        || grid.x_mm[0] != 0.
        || grid.y_mm[0] != 0.
        || grid.cells.len() != (nx - 1) * (ny - 1)
        || source.len() != grid.cells.len()
    {
        return Err(MESH.into());
    }
    let n = grid.primary.len();
    if !(1..=128).contains(&n) {
        return Err(MESH.into());
    }
    let mut layers = Vec::with_capacity(n);
    for (layer, &count) in frame.layer_turns.iter().enumerate() {
        if count == 0 || count > n - layers.len() {
            return Err(MESH.into());
        }
        layers.resize(layers.len() + count, layer);
    }
    if layers.len() != n {
        return Err(MESH.into());
    }

    // Solve 4d² + 2(W+H)d = A in a form stable for thin frames.
    let volume_mm3 = frame.mass_kg / frame.material.density_kg_m3 * 1e9;
    let area = volume_mm3 / path_mm;
    let span = grid.x_mm[nx - 1] + grid.y_mm[ny - 1];
    let d = area / (span + span.hypot(2. * area.sqrt()));
    let q = frame.core_w * 1e3 / volume_mm3;
    if !d.is_finite() || d <= 0. || !q.is_finite() || q < 0. {
        return Err(FRAME_ERROR.into());
    }
    let x_mm = axis(&grid.x_mm, d)?;
    let y_mm = axis(&grid.y_mm, d)?;
    let stride = x_mm.len() - 1;
    let cells = stride * (y_mm.len() - 1);
    let mut result = Grid {
        x_mm,
        y_mm,
        thickness_mm: d,
        turn: vec![None; cells],
        source_w_cm3: vec![q; cells],
        region: vec![CORE; cells],
    };

    // Sweep each horizontal row. An insulation gap connects only consecutive
    // turns present at this y. A missing short layer must not turn the whole
    // clearance above it into one large interlayer barrier.
    for (j, row) in grid.cells.chunks_exact(nx - 1).enumerate() {
        let start = (j + WALL_CELLS) * stride + WALL_CELLS;
        let src = j * (nx - 1);
        result.source_w_cm3[start..start + nx - 1].copy_from_slice(&source[src..src + nx - 1]);
        let mut left = None;
        for (i, cell) in row.iter().enumerate() {
            let pos = start + i;
            let Some(t) = cell.turn else {
                result.region[pos] = FILL;
                continue;
            };
            if t >= n {
                return Err(MESH.into());
            }
            if let Some((prev, gap)) = left {
                if t == prev + 1 {
                    let region = if layers[prev] == layers[t] {
                        TURN_GAP
                    } else {
                        LAYER_GAP
                    };
                    result.region[gap..pos].fill(region);
                }
            }
            result.region[pos] = COPPER;
            result.turn[pos] = Some(t);
            left = Some((t, pos + 1));
        }
    }
    Ok(result)
}

pub(super) fn core_stats(
    grid: &Grid,
    field_c: &[f64],
    ambient_c: f64,
    path_mm: f64,
    frame: &Frame,
    step: Option<Advance<'_>>,
) -> Result<CoreStats, String> {
    let (nx, ny) = (grid.x_mm.len(), grid.y_mm.len());
    if nx < 2
        || ny < 2
        || field_c.len() != nx * ny
        || grid.region.len() != (nx - 1) * (ny - 1)
        || step.is_some_and(|s| !s.previous_c.is_empty() && s.previous_c.len() != field_c.len())
    {
        return Err(MESH.into());
    }
    let mut stats = CoreStats {
        peak_c: f64::NEG_INFINITY,
        ..Default::default()
    };
    let mut area = 0.;
    let mut rise = 0.;
    let mut delta = 0.;
    let old = step.map_or(&[][..], |s| s.previous_c);
    for (i, &region) in grid.region.iter().enumerate() {
        if region != CORE {
            continue;
        }
        let (x, y) = (i % (nx - 1), i / (nx - 1));
        let a = (grid.x_mm[x + 1] - grid.x_mm[x]) * (grid.y_mm[y + 1] - grid.y_mm[y]);
        area += a;
        // Each corner carries exactly one quarter of this cell's heat
        // capacity, including vertices shared with the winding domain.
        let j = y * nx + x;
        for node in [j, j + 1, j + nx, j + nx + 1] {
            let t = field_c[node];
            rise += a * 0.25 * (t - ambient_c);
            delta += a * 0.25 * (t - old.get(node).copied().unwrap_or(ambient_c));
            if t > stats.peak_c {
                stats.peak_c = t;
                stats.peak_x_mm = grid.x_mm[node % nx];
                stats.peak_y_mm = grid.y_mm[node / nx];
            }
        }
    }
    let mass = area * path_mm * 1e-9 * frame.material.density_kg_m3;
    if !mass.is_finite() || (mass - frame.mass_kg).abs() > frame.mass_kg * 1e-9 {
        return Err(FRAME_ERROR.into());
    }
    stats.mean_c = ambient_c + rise / area;
    if !stats.mean_c.is_finite() || !stats.peak_c.is_finite() {
        return Err(FAILED.into());
    }
    if let Some(s) = step {
        let capacity_per_mm2 =
            path_mm * 1e-9 * frame.material.density_kg_m3 * frame.material.specific_j_kgk;
        let stored_j = rise * capacity_per_mm2;
        let storage_w = delta * capacity_per_mm2 / s.dt_s;
        if s.dt_s <= 0. || !stored_j.is_finite() || !storage_w.is_finite() {
            return Err(FAILED.into());
        }
        stats.stored_j = Some(stored_j);
        stats.storage_w = Some(storage_w);
    }
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH_MM: f64 = 10.;

    // Widths and heights are in mm. The third turn is shorter than its
    // neighbours. Two adjacent layers are both primary.
    fn sample() -> (ac::Harmonic, Frame) {
        let mut cells = Vec::new();
        for j in 0..3 {
            let short = (j == 1).then_some(2);
            for turn in [
                None,
                Some(0),
                Some(0),
                None,
                Some(1),
                None,
                short,
                None,
                None,
                Some(3),
                None,
            ] {
                cells.push(ac::Cell {
                    turn,
                    j_a_mm2: 0.,
                    j_mean_re_a_mm2: 0.,
                    j_mean_im_a_mm2: 0.,
                    eddy_a_mm2: 0.,
                    loss_w_cm3: if turn.is_some() { 2. } else { 0. },
                    b_mt: 0.,
                });
            }
        }
        let h = ac::Harmonic {
            order: 1,
            frequency_hz: 50000.,
            rms_a: 1.,
            skin_mm: 0.3,
            turn_skin_mm: vec![],
            loss_w: 0.28,
            dc_w: 0.,
            coarse_w: 0.28,
            rac_mohm: 280.,
            rdc_mohm: 0.,
            leakage_uh: 0.,
            balance_error: 0.,
            current_error: 0.,
            x_mm: vec![0., 1., 1.25, 2., 3., 4., 5., 6., 6.25, 7., 8., 10.],
            y_mm: vec![0., 1., 3., 4.],
            cells,
            turn_loss_w: vec![0.08, 0.08, 0.04, 0.08],
            primary: vec![true, true, true, false],
        };
        let material = AssemblySettings::default();
        let frame = Frame {
            material,
            local: None,
            // 12 × 6 rectangle with 10 × 4 hole, wall thickness 1 mm.
            mass_kg: 32. * PATH_MM * 1e-9 * material.density_kg_m3,
            core_w: 1.6,
            peak_mt: 50.,
            layer_turns: vec![2, 1, 1],
        };
        (h, frame)
    }

    fn close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-10 * expected.abs().max(1.),
            "{actual} vs {expected}"
        );
    }

    #[test]
    fn extension_preserves_turn_power_and_only_insulates_overlapping_heights() {
        let (h, frame) = sample();
        let q: Vec<_> = h.cells.iter().map(|c| c.loss_w_cm3).collect();
        let g = extend(&h, &q, PATH_MM, &frame).unwrap();
        close(g.thickness_mm, 1.);
        close(*g.x_mm.last().unwrap(), 12.);
        close(*g.y_mm.last().unwrap(), 6.);
        let w = g.x_mm.len() - 1;
        for j in 0..3 {
            let start = (j + WALL_CELLS) * w + WALL_CELLS;
            let expected = if j == 1 {
                [0, 1, 1, 2, 1, 3, 1, 3, 3, 1, 0]
            } else {
                [0, 1, 1, 2, 1, 0, 0, 0, 0, 1, 0]
            };
            assert_eq!(&g.region[start..start + 11], &expected);
        }
        let mut core_w = 0.;
        let mut turns = [0.; 4];
        for (i, &region) in g.region.iter().enumerate() {
            let (x, y) = (i % w, i / w);
            let volume_cm3 =
                (g.x_mm[x + 1] - g.x_mm[x]) * (g.y_mm[y + 1] - g.y_mm[y]) * PATH_MM * 1e-3;
            let watts = g.source_w_cm3[i] * volume_cm3;
            match region {
                CORE => {
                    assert_eq!(g.turn[i], None);
                    close(g.source_w_cm3[i], 5.);
                    core_w += watts;
                }
                COPPER => turns[g.turn[i].unwrap()] += watts,
                _ => {
                    assert_eq!(g.turn[i], None);
                    close(watts, 0.);
                }
            }
        }
        close(core_w, frame.core_w);
        for (actual, expected) in turns.into_iter().zip(h.turn_loss_w) {
            close(actual, expected);
        }
    }

    #[test]
    fn bilinear_field_integrates_core_energy_and_signed_storage_exactly() {
        let (h, frame) = sample();
        let g = extend(&h, &vec![0.; h.cells.len()], PATH_MM, &frame).unwrap();
        let mut field = Vec::new();
        for &y in &g.y_mm {
            for &x in &g.x_mm {
                // By symmetry, the mean over the annulus equals the value at
                // its centre. Include an unrelated hot spot inside the hole.
                field.push(if x > 1. && x < 11. && y > 1. && y < 5. {
                    999.
                } else {
                    25. + x + y + 0.1 * x * y
                });
            }
        }
        let steady = core_stats(&g, &field, 25., PATH_MM, &frame, None).unwrap();
        close(steady.mean_c, 25. + 6. + 3. + 0.1 * 6. * 3.);
        close(steady.peak_x_mm, 12.);
        close(steady.peak_y_mm, 6.);
        close(steady.peak_c, 25. + 12. + 6. + 0.1 * 12. * 6.);
        assert!(steady.storage_w.is_none() && steady.stored_j.is_none());
        for previous_c in [vec![], vec![45.; field.len()]] {
            let step = Advance {
                previous_c: &previous_c,
                dt_s: 2.,
                copper_j_m3k: 3.45e6,
                insulation_j_m3k: 1.6e6,
            };
            let t = core_stats(&g, &field, 25., PATH_MM, &frame, Some(step)).unwrap();
            let capacity = frame.mass_kg * frame.material.specific_j_kgk;
            let old = previous_c.first().copied().unwrap_or(25.);
            close(t.stored_j.unwrap(), capacity * (steady.mean_c - 25.));
            close(t.storage_w.unwrap(), capacity * (steady.mean_c - old) / 2.);
        }
    }

    #[test]
    fn a_core_source_alone_heats_the_window_and_escapes_through_outer_edges() {
        let (h, frame) = sample();
        let g = extend(&h, &vec![0.; h.cells.len()], PATH_MM, &frame).unwrap();
        let metres = |v: &[f64]| v.iter().map(|x| x * 1e-3).collect::<Vec<_>>();
        let p = wl_solver::heat::Problem {
            x_m: &metres(&g.x_mm),
            y_m: &metres(&g.y_mm),
            k_w_mk: &g
                .region
                .iter()
                .map(|&i| [4., 385., 2., 3., 5.][usize::from(i)])
                .collect::<Vec<_>>(),
            source_w_m3: &g.source_w_cm3.iter().map(|q| q * 1e6).collect::<Vec<_>>(),
            ambient_c: 25.,
            h_w_m2k: [500.; 4],
        };
        let f = wl_solver::heat::solve(&p, &mut || true).unwrap();
        assert!(f.temperature_c.iter().all(|&t| t > 25.));
        close(
            f.outward_w_m.iter().sum::<f64>() * PATH_MM * 1e-3,
            frame.core_w,
        );
    }

    #[test]
    fn invalid_material_geometry_or_winding_map_is_rejected() {
        let (h, mut f) = sample();
        let zeros = vec![0.; h.cells.len()];
        for bad in [
            AssemblySettings {
                turn_w_mk: f64::NAN,
                ..f.material
            },
            AssemblySettings {
                specific_j_kgk: 0.,
                ..f.material
            },
            AssemblySettings {
                density_kg_m3: -1.,
                ..f.material
            },
            AssemblySettings {
                layer_j_m3k: f64::INFINITY,
                ..f.material
            },
        ] {
            assert!(bad.check().is_err());
        }
        assert!(extend(&h, &zeros, 0., &f).is_err());
        assert!(extend(&h, &zeros[1..], PATH_MM, &f).is_err());
        f.layer_turns = vec![3, usize::MAX];
        assert!(extend(&h, &zeros, PATH_MM, &f).is_err());
        f.layer_turns = vec![2, 1, 1];
        f.mass_kg = 0.;
        assert!(extend(&h, &zeros, PATH_MM, &f).is_err());
    }
}
