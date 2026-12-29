//! Open-secondary fringing experiment in a linear, square-cornered frame.
//! The domain includes the window, ferrite, cut and an exterior air box.
//! The two cases differ only by the material in the right-leg cut and
//! the current required to reach the common left-leg flux. Neither is a
//! correction to superpose on a loaded winding loss.
use super::{axis, solve_mesh, validate, Field, Mesh, C, MAX_TURNS};
use wl_physics::Window;
use wl_types::{positive, Error, Result};

#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub wall_m: f64,
    /// Height of the air cut through the right leg, centered at y = H/2.
    pub gap_m: f64,
    /// Air distance from each outer core face to the A_z = 0 boundary.
    pub padding_m: f64,
    /// Real, constant relative permeability of the intact core material.
    pub mu_r: f64,
}

impl Geometry {
    pub fn validate(self, w: &Window) -> Result<()> {
        positive(w.width_m, "window width")?;
        positive(w.height_m, "window height")?;
        positive(self.wall_m, "core wall")?;
        positive(self.gap_m, "core air gap")?;
        positive(self.padding_m, "exterior air padding")?;
        positive(self.mu_r, "relative permeability")?;
        if self.mu_r < 1. {
            return Err(Error::Invalid("core permeability below air"));
        }
        let eps = 1e-10 * w.height_m;
        if self.gap_m <= eps || self.gap_m >= w.height_m - eps {
            return Err(Error::Invalid("gap must fit inside straight leg"));
        }
        let side = w.width_m.max(w.height_m);
        let outer = side + self.wall_m + self.padding_m;
        if !outer.is_finite() || self.wall_m.min(self.padding_m) <= 1e-12 * side {
            return Err(Error::Invalid(
                "core dimensions outside coordinate resolution",
            ));
        }
        Ok(())
    }

    pub(super) fn relative_reluctivity(self, w: &Window, x: f64, y: f64) -> f64 {
        let (width, height, wall) = (w.width_m, w.height_m, self.wall_m);
        let exterior = x < -wall || x > width + wall || y < -wall || y > height + wall;
        let window = (0.0..=width).contains(&x) && (0.0..=height).contains(&y);
        let cut = x > width && (2. * y - height).abs() < self.gap_m;
        if exterior || window || cut {
            1.
        } else {
            self.mu_r.recip()
        }
    }

    /// Continuous lifting for the common winding potential. Nodal values
    /// are one in the window and decay to zero through the frame.
    pub(super) fn lift(self, w: &Window, x: f64, y: f64) -> f64 {
        let outside = (-x).max(x - w.width_m).max(-y).max(y - w.height_m);
        (1. - outside / self.wall_m).clamp(0., 1.)
    }

    pub(super) fn mesh(self, w: &Window, delta: f64, resolution: usize) -> Result<Mesh> {
        let coordinates = |across| {
            let nodes = axis(w, delta, resolution, across, Some(self.gap_m))?;
            self.extend(nodes, resolution, across)
        };
        let ys = coordinates(false)?;
        let centered = |a: f64, b: f64| (a + b - w.height_m).abs() <= 1e-13 * w.height_m;
        // The source and material must reflect onto themselves, including
        // every individual current constraint. Offset foils need a full solve.
        let mirror_y = ys.len() % 2 == 1
            && w.blocks.iter().all(|b| centered(b.y_m, b.y_m + b.height_m))
            && ys
                .iter()
                .zip(ys.iter().rev())
                .all(|(&a, &b)| centered(a, b));
        Ok(Mesh {
            xs: coordinates(true)?,
            ys,
            delta,
            mirror_y,
        })
    }

    fn extend(self, mut coords: Vec<f64>, res: usize, across: bool) -> Result<Vec<f64>> {
        // Resolve both pole edges in x. In y the core end faces are
        // distant from the cut and can be graded on the wall scale.
        let wall = self.wall_m;
        let mut step = wall / (8. * res as f64);
        if across {
            step = step.min(self.gap_m / (4. * res as f64));
        }
        let graded = |length: f64| -> Result<Vec<f64>> {
            let mut points = Vec::new();
            let (mut pos, mut h) = (0., step);
            while pos + 1.4 * h < length {
                pos += h;
                points.push(pos);
                h *= 1. + 1.5 / res as f64;
                if points.len() > 4096 {
                    return Err(Error::MeshTooLarge);
                }
            }
            Ok(points)
        };
        let half = graded(0.5 * wall)?;
        let mut depth = half.clone();
        depth.push(0.5 * wall);
        depth.extend(half.into_iter().rev().map(|p| wall - p));
        depth.push(wall);
        depth.extend(graded(self.padding_m)?.into_iter().map(|p| wall + p));
        depth.push(wall + self.padding_m);
        let end = *coords.last().unwrap();
        let mut all: Vec<_> = depth.iter().rev().map(|p| -p).collect();
        all.append(&mut coords);
        all.extend(depth.iter().map(|p| end + p));
        if all.len() > 4096 {
            return Err(Error::MeshTooLarge);
        }
        if all.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(Error::Invalid("degenerate fringing grid"));
        }
        Ok(all)
    }
}

#[derive(Debug)]
pub struct Case {
    pub field: Field,
    /// Normalized complex RMS A_z in Wb/m, at nodes ordered x-fast.
    pub az: Vec<[f64; 2]>,
    /// Real RMS current in each primary turn. Each secondary has zero net current.
    pub primary_rms_a: f64,
    /// Magnitude of the complex mean cross-leg B at the intact left midplane.
    pub b_rms_t: f64,
}

#[derive(Debug)]
pub struct Pair {
    pub gapped: Case,
    pub closed: Case,
}

pub(super) fn cross_leg_b(field: &Field, potentials: &[C], wall: f64, height: f64) -> Result<f64> {
    let ny = field.y_m.len();
    let index = |axis: &[f64], p: f64| {
        axis.binary_search_by(|x| x.total_cmp(&p))
            .map_err(|_| Error::Numerical("missing flux reference node"))
    };
    let y = index(&field.y_m, height * 0.5)?;
    let left = index(&field.x_m, -wall)? * ny + y;
    let right = index(&field.x_m, 0.)? * ny + y;
    // B_y = -dA_z/dx. The complex difference integrates this component
    // exactly across the wall, including nonuniform and phase-lagged B.
    let b_unit = (potentials[left] - potentials[right]).norm() / wall;
    if !b_unit.is_finite() {
        return Err(Error::Numerical("non-finite left-leg flux"));
    }
    Ok(b_unit)
}

pub(super) fn export_az(field: &Field, potentials: &[C], gain: f64) -> Result<Vec<[f64; 2]>> {
    let ny = field.y_m.len();
    let mut az = Vec::with_capacity(potentials.len());
    for j in 0..ny {
        for i in 0..field.x_m.len() {
            let z = potentials[i * ny + j] * gain;
            if !z.is_finite() {
                return Err(Error::Numerical("non-finite normalized potential"));
            }
            az.push([z.re, z.im]);
        }
    }
    Ok(az)
}

impl Case {
    /// The solution is linear, so one unit-current solve determines both the
    /// current needed for a specified flux and the entire normalized field.
    fn at_flux(
        (mut field, potentials): (Field, Vec<C>),
        wall: f64,
        height: f64,
        target: f64,
    ) -> Result<Self> {
        let b_unit = cross_leg_b(&field, &potentials, wall, height)?;
        let gain = target / b_unit;
        let square = gain * gain;
        if !square.is_finite() || square <= 0. {
            return Err(Error::Numerical("invalid flux normalization"));
        }
        let az = export_az(&field, &potentials, gain)?;
        for cell in &mut field.cells {
            cell.j = cell.j.map(|v| v * gain);
            cell.j_sq *= square;
            cell.eddy_sq *= square;
            cell.b_sq *= square;
            if !cell.j_sq.is_finite() || !cell.eddy_sq.is_finite() || !cell.b_sq.is_finite() {
                return Err(Error::Numerical("non-finite normalized field"));
            }
        }
        for value in field.turn_loss_w_m.iter_mut().chain([
            &mut field.loss_w_m,
            &mut field.dc_w_m,
            &mut field.reactive_var_m,
        ]) {
            *value *= square;
            if !value.is_finite() {
                return Err(Error::Numerical("non-finite normalized power"));
            }
        }
        Ok(Self {
            field,
            az,
            primary_rms_a: gain,
            b_rms_t: b_unit * gain,
        })
    }
}

/// Compare a gapped frame with an intact frame on exactly the same grid.
/// Input uses the ordinary balanced winding convention, with one insulated
/// turn per block. Only the sign identifies the winding in this experiment.
/// The primary series current is determined separately in each case.
pub fn solve(
    w: &Window,
    geometry: Geometry,
    frequency_hz: f64,
    conductivity_s_m: f64,
    resolution: usize,
    target_b_rms_t: f64,
    mut active: impl FnMut() -> bool,
) -> Result<Pair> {
    let uniform = [conductivity_s_m; MAX_TURNS];
    let turns = uniform.get(..w.blocks.len()).ok_or(Error::MeshTooLarge)?;
    let delta = validate(w, frequency_hz, turns, conductivity_s_m, resolution)?;
    geometry.validate(w)?;
    positive(target_b_rms_t, "reference flux density")?;
    if !active() {
        return Err(Error::Cancelled);
    }
    let mesh = geometry.mesh(w, delta, resolution)?;
    let mut drive = w.clone();
    for b in &mut drive.blocks {
        b.ampere_turns = if b.ampere_turns > 0. { 1. } else { 0. };
    }
    let mut run = |mesh, frame| {
        if !active() {
            return Err(Error::Cancelled);
        }
        let solution = solve_mesh(&drive, frequency_hz, turns, mesh, Some(frame), &mut active)?;
        Case::at_flux(solution, geometry.wall_m, w.height_m, target_b_rms_t)
    };
    let gapped = run(mesh.clone(), geometry)?;
    let closed = run(
        mesh,
        Geometry {
            gap_m: 0.,
            ..geometry
        },
    )?;
    Ok(Pair { gapped, closed })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use wl_physics::Block;

    pub(crate) const FRAME: Geometry = Geometry {
        wall_m: 12e-3,
        gap_m: 1e-3,
        padding_m: 40e-3,
        mu_r: 2200.,
    };
    const SIGMA: f64 = 58e6;

    pub(crate) fn sample() -> Window {
        let mut blocks = vec![];
        for (start, pitch, sign) in [(2., 2. / 6., 1.), (5.5, 5. / 6., -2.), (12., 2. / 6., 1.)] {
            for i in 0..6 {
                blocks.push(Block {
                    x_m: (start + pitch * (i as f64 + 0.05)) * 1e-3,
                    y_m: 3e-3,
                    width_m: pitch * 0.9e-3,
                    height_m: 48e-3,
                    ampere_turns: sign,
                });
            }
        }
        Window {
            width_m: 16e-3,
            height_m: 54e-3,
            blocks,
        }
    }

    #[test]
    fn matched_mesh_flux_and_open_circuit_constraints() {
        use wl_physics::MU_0;
        let w = sample();
        let b = 0.053;
        let pair = solve(&w, FRAME, 50e3, SIGMA, 2, b, || true).unwrap();
        assert_eq!(pair.closed.field.x_m, pair.gapped.field.x_m);
        assert_eq!(pair.closed.field.y_m, pair.gapped.field.y_m);
        // A 1D reluctance estimate would assign the full mechanical gap
        // to the additional MMF. The pole field spreads beyond the core.
        let equivalent_gap =
            MU_0 * 12. * (pair.gapped.primary_rms_a - pair.closed.primary_rms_a) / b;
        assert!((0.5..1.).contains(&(equivalent_gap / FRAME.gap_m)));
        for case in [pair.gapped, pair.closed] {
            let f = case.field;
            let nx = f.x_m.len();
            let ny = f.y_m.len();
            assert_eq!(case.az.len(), nx * ny);
            let az = |i: usize, j: usize| {
                let [re, im] = case.az[i + nx * j];
                C::new(re, im)
            };
            for i in 0..nx {
                assert_eq!(az(i, 0), C::ZERO);
                assert_eq!(az(i, ny - 1), C::ZERO);
            }
            for j in 0..ny {
                assert_eq!(az(0, j), C::ZERO);
                assert_eq!(az(nx - 1, j), C::ZERO);
            }
            let y = f.y_m.iter().position(|&p| p == 0.5 * w.height_m).unwrap();
            let left = f.x_m.iter().position(|&p| p == -FRAME.wall_m).unwrap();
            let right = f.x_m.iter().position(|&p| p == 0.).unwrap();
            assert!(((az(left, y) - az(right, y)).norm() / FRAME.wall_m - b).abs() < 1e-12);
            assert!(f.balance_error < 1e-8 && f.current_error < 1e-8);
            let mut currents = vec![C::ZERO; w.blocks.len()];
            for (i, cell) in f.cells.iter().enumerate() {
                if let Some(t) = cell.foil {
                    let (x, y) = (i % (nx - 1), i / (nx - 1));
                    let ds = (f.x_m[x + 1] - f.x_m[x]) * (f.y_m[y + 1] - f.y_m[y]);
                    currents[t] += C::new(cell.j[0], cell.j[1]) * ds;
                }
            }
            for (t, block) in w.blocks.iter().enumerate() {
                let target = if block.ampere_turns > 0. {
                    case.primary_rms_a
                } else {
                    0.
                };
                assert!((currents[t] - target).norm() < 1e-8);
                // Even electrically open foils dissipate circulating loss.
                assert!(f.turn_loss_w_m[t] > 0.);
            }
        }
    }

    #[test]
    fn reflection_preserves_the_full_solution_and_offset_foils_stay_asymmetric() {
        let mut w = sample();
        let pair = solve(&w, FRAME, 50e3, SIGMA, 1, 0.053, || true).unwrap();
        let reference = &pair.gapped;
        let nx = reference.field.x_m.len();
        let rows = reference.az.chunks_exact(nx);
        assert!(rows.clone().eq(rows.rev()));
        let mesh = Mesh {
            delta: reference.field.delta_m,
            xs: reference.field.x_m.clone(),
            ys: reference.field.y_m.clone(),
            mirror_y: false,
        };
        let mut drive = w.clone();
        for b in &mut drive.blocks {
            b.ampere_turns = if b.ampere_turns > 0. { 1. } else { 0. };
        }
        let raw = solve_mesh(
            &drive,
            50e3,
            &vec![SIGMA; w.blocks.len()],
            mesh,
            Some(FRAME),
            || true,
        )
        .unwrap();
        let full = Case::at_flux(raw, FRAME.wall_m, w.height_m, 0.053).unwrap();
        assert!((full.primary_rms_a / reference.primary_rms_a - 1.).abs() < 1e-9);
        assert!((full.field.loss_w_m / reference.field.loss_w_m - 1.).abs() < 1e-9);
        assert_eq!(full.az.len(), reference.az.len());
        for (a, b) in full.az.iter().flatten().zip(reference.az.iter().flatten()) {
            assert!((a - b).abs() < 1e-12);
        }
        w.blocks[0].y_m += 0.001;
        let offset = solve(&w, FRAME, 50e3, SIGMA, 1, 0.053, || true)
            .unwrap()
            .gapped
            .field;
        assert!(offset.current_error < 1e-8);
        assert!(offset.y_m.contains(&0.004));
        assert!(!offset.y_m.contains(&0.050));
    }

    #[test]
    fn fringing_increment_converges_with_resolution_and_air_padding() {
        let estimate = |res, padding_m| {
            let pair = solve(
                &sample(),
                Geometry { padding_m, ..FRAME },
                50e3,
                SIGMA,
                res,
                0.053,
                || true,
            )
            .unwrap();
            let eddy = |case: Case| case.field.loss_w_m - case.field.dc_w_m;
            eddy(pair.gapped) - eddy(pair.closed)
        };
        let [coarse, medium, fine] = [1, 2, 3].map(|r| estimate(r, FRAME.padding_m));
        assert!(fine > 0.);
        assert!((fine - medium).abs() < (medium - coarse).abs());
        assert!((medium / fine - 1.).abs() < 0.015);
        let farther = estimate(1, 2. * FRAME.padding_m);
        assert!((coarse / farther - 1.).abs() < 0.025);
    }

    #[test]
    fn air_core_has_no_increment_and_ordering_does_not_choose_drive() {
        let mut w = sample();
        let free = Geometry { mu_r: 1., ..FRAME };
        let unit = solve(&w, free, 50e3, SIGMA, 1, 1e-3, || true).unwrap();
        assert_eq!(unit.closed.az, unit.gapped.az);
        assert_eq!(
            unit.closed.field.turn_loss_w_m,
            unit.gapped.field.turn_loss_w_m
        );
        // Choose an open secondary as the algebraic lift reference and
        // double the specified flux. The physical solution must simply scale.
        w.blocks.rotate_left(6);
        let twice = solve(&w, free, 50e3, SIGMA, 1, 2e-3, || true).unwrap();
        assert!((twice.gapped.primary_rms_a / unit.gapped.primary_rms_a - 2.).abs() < 1e-8);
        assert!((twice.gapped.field.loss_w_m / unit.gapped.field.loss_w_m - 4.).abs() < 1e-8);
    }

    #[test]
    fn rejects_invalid_geometry_and_honors_cancel_and_budget() {
        let w = sample();
        for geometry in [
            Geometry { gap_m: 0., ..FRAME },
            Geometry {
                gap_m: w.height_m,
                ..FRAME
            },
            Geometry {
                gap_m: f64::NAN,
                ..FRAME
            },
            Geometry {
                wall_m: 0.,
                ..FRAME
            },
            Geometry {
                padding_m: f64::INFINITY,
                ..FRAME
            },
            Geometry { mu_r: 0.5, ..FRAME },
        ] {
            let err = solve(&w, geometry, 50e3, SIGMA, 1, 0.1, || panic!()).unwrap_err();
            assert!(matches!(err, Error::Invalid(_)));
        }
        let err = solve(&w, FRAME, 50e3, SIGMA, 1, f64::NAN, || panic!()).unwrap_err();
        assert!(matches!(err, Error::Invalid(_)));
        let err = solve(&w, FRAME, 50e3, SIGMA, 16, 0.1, || true).unwrap_err();
        assert_eq!(err, Error::MeshTooLarge);
        let mut calls = 0;
        let err = solve(&w, FRAME, 50e3, SIGMA, 1, 0.1, || {
            calls += 1;
            calls < 100
        })
        .unwrap_err();
        assert_eq!(err, Error::Cancelled);
    }
}
