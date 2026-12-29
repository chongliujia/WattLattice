//! Steady and transient 2D heat conduction on a material-aligned rectangular Q1 mesh.
//! Each cell has constant isotropic conductivity and volumetric heat generation.
//! All powers are per metre perpendicular to the section.

use super::band::{Band, Cholesky};
pub use wl_types::Error;
use wl_types::{nonnegative, positive, Result};

#[derive(Debug)]
pub struct Problem<'a> {
    /// Strictly increasing node coordinates, in metres.
    pub x_m: &'a [f64],
    pub y_m: &'a [f64],
    /// Cell data with x varying fastest, index y * (x_m.len() - 1) + x.
    pub k_w_mk: &'a [f64],
    pub source_w_m3: &'a [f64],
    pub ambient_c: f64,
    /// Left, right, bottom, top. Zero means an insulated edge.
    pub h_w_m2k: [f64; 4],
}

/// Backward Euler initial data on the same mesh as the heat problem.
#[derive(Debug, Clone, Copy)]
pub struct TimeStep<'a> {
    /// Last accepted nodal temperatures, x fastest. Empty starts at ambient.
    pub previous_c: &'a [f64],
    /// Volumetric heat capacity per cell, in J/(m³·K).
    pub capacity_j_m3k: &'a [f64],
    pub dt_s: f64,
}

#[derive(Debug)]
pub struct Storage {
    /// Internal energy above ambient per metre at the end of the step.
    pub stored_j_m: f64,
    /// Change in stored energy per second per metre. Negative while cooling.
    pub storage_w_m: f64,
}

#[derive(Debug)]
pub struct Field {
    /// Nodal temperatures, index y * x_m.len() + x.
    pub temperature_c: Vec<f64>,
    /// Integrated boundary heat flows, ordered as in Problem::h_w_m2k.
    pub outward_w_m: [f64; 4],
    pub source_w_m: f64,
    /// A steady problem has no specified heat capacities or prior state.
    pub storage: Option<Storage>,
}

/// Reuse a single thermal factorization across successive sources or steps.
/// Changing the mesh, material data, cooling coefficients or time step
/// replaces the factor. For `n` nodes and half-bandwidth `b = min(nx, ny) + 1`,
/// limits are `n <= 100_000`, `b <= 256`, `n*b² <= 900_000_000`, and
/// `n*(b+1) <= 8_000_000` doubles of matrix storage.
#[derive(Default)]
pub struct Workspace {
    cached: Option<Cached>,
    #[cfg(test)]
    factorizations: usize,
}

struct Cached {
    x_m: Vec<f64>,
    y_m: Vec<f64>,
    k_w_mk: Vec<f64>,
    h_w_m2k: [f64; 4],
    transient: Option<(f64, Vec<f64>)>,
    factor: Cholesky,
}

impl Cached {
    fn new(p: &Problem<'_>, step: Option<TimeStep<'_>>, factor: Cholesky) -> Self {
        Self {
            x_m: p.x_m.to_vec(),
            y_m: p.y_m.to_vec(),
            k_w_mk: p.k_w_mk.to_vec(),
            h_w_m2k: p.h_w_m2k,
            transient: step.map(|s| (s.dt_s, s.capacity_j_m3k.to_vec())),
            factor,
        }
    }

    fn matches(&self, p: &Problem<'_>, step: Option<TimeStep<'_>>) -> bool {
        self.x_m == p.x_m
            && self.y_m == p.y_m
            && self.k_w_mk == p.k_w_mk
            && self.h_w_m2k == p.h_w_m2k
            && self.transient.as_ref().map(|(dt, cv)| (*dt, cv.as_slice()))
                == step.map(|s| (s.dt_s, s.capacity_j_m3k))
    }
}

enum Matrix<'a> {
    Assemble(Band),
    Reuse(&'a Cholesky),
}

impl Workspace {
    /// Solve the steady problem or advance one implicit step. Sources,
    /// ambient and prior temperatures are read on every call. Returning
    /// false from `progress` cancels without storing a partial factor.
    pub fn solve(
        &mut self,
        p: &Problem<'_>,
        step: Option<TimeStep<'_>>,
        progress: &mut dyn FnMut() -> bool,
    ) -> Result<Field> {
        solve_field(p, step, progress, Some(self))
    }
}

/// Solve -div(k grad T) = q with -k dT/dn = h (T - Tamb) on the perimeter.
/// Returning false at a progress checkpoint cancels the entire solve.
pub fn solve(p: &Problem<'_>, progress: &mut dyn FnMut() -> bool) -> Result<Field> {
    solve_field(p, None, progress, None)
}

/// One implicit step with end-of-step heat generation and Robin fluxes.
/// A fully insulated problem is well posed thanks to the positive capacity.
pub fn advance(
    p: &Problem<'_>,
    step: TimeStep<'_>,
    progress: &mut dyn FnMut() -> bool,
) -> Result<Field> {
    solve_field(p, Some(step), progress, None)
}

fn solve_field(
    p: &Problem<'_>,
    step: Option<TimeStep<'_>>,
    progress: &mut dyn FnMut() -> bool,
    mut workspace: Option<&mut Workspace>,
) -> Result<Field> {
    let (nx, ny) = (p.x_m.len(), p.y_m.len());
    for axis in [p.x_m, p.y_m] {
        if axis.len() < 2 {
            return Err(Error::Invalid("thermal axis length"));
        }
        for pair in axis.windows(2) {
            positive(pair[1] - pair[0], "thermal mesh spacing")?;
        }
    }
    if !p.ambient_c.is_finite() || p.ambient_c < -273.15 {
        return Err(Error::Invalid("ambient temperature"));
    }
    for h in p.h_w_m2k {
        nonnegative(h, "heat transfer coefficient")?;
    }
    if step.is_none() && p.h_w_m2k == [0.; 4] {
        return Err(Error::Invalid("thermal mesh needs a cooled edge"));
    }
    let n = nx.checked_mul(ny).ok_or(Error::MeshTooLarge)?;
    let cells = (nx - 1) * (ny - 1);
    if p.k_w_mk.len() != cells || p.source_w_m3.len() != cells {
        return Err(Error::Invalid("thermal cell data length"));
    }
    if let Some(s) = step {
        positive(s.dt_s, "thermal time step")?;
        if s.capacity_j_m3k.len() != cells || (!s.previous_c.is_empty() && s.previous_c.len() != n)
        {
            return Err(Error::Invalid("thermal time step data length"));
        }
    }
    if !progress() {
        return Err(Error::Cancelled);
    }

    // Put the shorter axis inside the band. Solve for temperature rise so
    // the ambient offset never enters the linear system or its heat balance.
    let (sx, sy) = if nx <= ny { (1, nx) } else { (ny, 1) };
    let mut matrix = if let Some(w) = workspace.as_deref_mut() {
        // Drop a mismatched factor before allocating a replacement.
        if w.cached.as_ref().is_some_and(|c| !c.matches(p, step)) {
            w.cached = None;
        }
        match &w.cached {
            Some(c) => Matrix::Reuse(&c.factor),
            None => Matrix::Assemble(Band::thermal(n, sx + sy)?),
        }
    } else {
        Matrix::Assemble(Band::new(n, sx + sy)?)
    };
    let mut rise = vec![0.; n];
    let mut transient = step.map(|s| (s, vec![0.; n]));
    let mut source_w_m = 0.;
    for (j, ys) in p.y_m.windows(2).enumerate() {
        let dy = ys[1] - ys[0];
        for (i, xs) in p.x_m.windows(2).enumerate() {
            let cell = j * (nx - 1) + i;
            if cell % 512 == 0 && !progress() {
                return Err(Error::Cancelled);
            }
            let dx = xs[1] - xs[0];
            let k = p.k_w_mk[cell];
            let q = p.source_w_m3[cell];
            positive(k, "thermal conductivity")?;
            nonnegative(q, "heat generation")?;
            let power = q * dx * dy;
            source_w_m += power;
            let a = i * sx + j * sy;
            let (b, c, d) = (a + sx, a + sy, a + sx + sy);

            for node in [a, b, c, d] {
                rise[node] += power * 0.25;
            }
            if let Some((s, mass)) = &mut transient {
                // Row sum of the Q1 mass matrix is the integral of N_i.
                // Each adjacent cell supplies one quarter of its own capacity.
                let cv = s.capacity_j_m3k[cell];
                positive(cv, "volumetric heat capacity")?;
                let quarter = cv * dx * dy * 0.25;
                for node in [a, b, c, d] {
                    mass[node] += quarter;
                }
            }
            if let Matrix::Assemble(m) = &mut matrix {
                // Exact integrals of k grad(N_i) · grad(N_j) for the four
                // bilinear basis functions in order (00, 10, 01, 11).
                let kx = (dy / dx) * k / 6.;
                let ky = (dx / dy) * k / 6.;
                for node in [a, b, c, d] {
                    m.add(node, node, 2. * (kx + ky));
                }
                m.add(a, b, ky - 2. * kx);
                m.add(c, d, ky - 2. * kx);
                m.add(a, c, kx - 2. * ky);
                m.add(b, d, kx - 2. * ky);
                m.add(a, d, -kx - ky);
                m.add(b.min(c), b.max(c), -kx - ky);
            }
        }
    }

    // Each boundary segment contributes the consistent Robin matrix
    // h L / 6 * [[2,1],[1,2]]. Integrate the solved flux on the same edges.
    let edges = [
        (0, sy, p.y_m),
        ((nx - 1) * sx, sy, p.y_m),
        (0, sx, p.x_m),
        ((ny - 1) * sy, sx, p.x_m),
    ];
    let segments = || {
        edges
            .into_iter()
            .enumerate()
            .flat_map(|(side, (start, stride, axis))| {
                axis.windows(2).enumerate().map(move |(i, pair)| {
                    let a = start + i * stride;
                    (side, a, a + stride, p.h_w_m2k[side] * (pair[1] - pair[0]))
                })
            })
    };
    if let Matrix::Assemble(m) = &mut matrix {
        for (_, a, b, g) in segments() {
            m.add(a, a, g / 3.);
            m.add(a, b, g / 6.);
            m.add(b, b, g / 3.);
        }
    }
    // Convert the public x-fast ordering to the internal band ordering.
    // Each nonlinear trial always starts from the same accepted state.
    let nodes = || (0..ny).flat_map(|j| (0..nx).map(move |i| (j * nx + i, i * sx + j * sy)));
    let previous = |s: &TimeStep<'_>, i: usize| s.previous_c.get(i).copied().unwrap_or(p.ambient_c);
    if let Some((s, mass)) = &transient {
        for (i, node) in nodes() {
            let old = previous(s, i);
            if !old.is_finite() || old < -273.15 {
                return Err(Error::Invalid("previous temperature"));
            }
            let rate = mass[node] / s.dt_s;
            positive(rate, "nodal heat capacity rate")?;
            if let Matrix::Assemble(m) = &mut matrix {
                m.add(node, node, rate);
            }
            rise[node] += rate * (old - p.ambient_c);
        }
    }
    let fresh = match matrix {
        Matrix::Assemble(m) => Some(m.factor_and_solve(&mut rise, progress)?),
        Matrix::Reuse(factor) => {
            factor.solve(&mut rise, progress)?;
            None
        }
    };
    let mut outward_w_m = [0.; 4];
    for (side, a, b, g) in segments() {
        outward_w_m[side] += g * 0.5 * (rise[a] + rise[b]);
    }
    let storage = if let Some((s, mass)) = &transient {
        let mut stored_j_m = 0.;
        let mut change_j_m = 0.;
        for (i, node) in nodes() {
            let old_rise = previous(s, i) - p.ambient_c;
            stored_j_m += mass[node] * rise[node];
            change_j_m += mass[node] * (rise[node] - old_rise);
        }
        if !stored_j_m.is_finite() {
            return Err(Error::Numerical("nonfinite thermal energy"));
        }
        Some(Storage {
            stored_j_m,
            storage_w_m: change_j_m / s.dt_s,
        })
    } else {
        None
    };
    let storage_w_m = storage.as_ref().map_or(0., |s| s.storage_w_m);
    let balance = source_w_m - outward_w_m.iter().sum::<f64>() - storage_w_m;
    if !balance.is_finite() || balance.abs() > 1e-7 * source_w_m.max(storage_w_m.abs()).max(1.) {
        return Err(Error::Numerical("thermal power imbalance"));
    }
    let mut temperature_c = Vec::with_capacity(n);
    for j in 0..ny {
        for i in 0..nx {
            let t = p.ambient_c + rise[i * sx + j * sy];
            if !t.is_finite() {
                return Err(Error::Numerical("nonfinite temperature"));
            }
            temperature_c.push(t);
        }
    }
    if let (Some(w), Some(factor)) = (workspace, fresh) {
        w.cached = Some(Cached::new(p, step, factor));
        #[cfg(test)]
        {
            w.factorizations += 1;
        }
    }
    Ok(Field {
        temperature_c,
        outward_w_m,
        source_w_m,
        storage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(value: f64, expected: f64) {
        assert!(
            (value - expected).abs() < 1e-8 * expected.abs().max(1.),
            "{value} != {expected}"
        );
    }

    fn two_cells() -> Problem<'static> {
        Problem {
            x_m: &[0., 0.001, 0.004],
            y_m: &[0., 0.002],
            k_w_mk: &[385., 2.],
            source_w_m3: &[1.5e6, 0.],
            ambient_c: 25.,
            h_w_m2k: [0., 35., 60., 15.],
        }
    }

    fn compare_fresh(w: &mut Workspace, p: &Problem<'_>, step: Option<TimeStep<'_>>, count: usize) {
        let actual = w.solve(p, step, &mut || true).unwrap();
        assert_eq!(w.factorizations, count);
        let expected = match step {
            Some(s) => advance(p, s, &mut || true),
            None => solve(p, &mut || true),
        }
        .unwrap();
        assert_eq!(actual.temperature_c, expected.temperature_c);
        assert_eq!(actual.outward_w_m, expected.outward_w_m);
        assert_eq!(actual.source_w_m, expected.source_w_m);
        let energy = |s: Storage| (s.stored_j_m, s.storage_w_m);
        assert_eq!(actual.storage.map(energy), expected.storage.map(energy));
    }

    #[test]
    fn workspace_reuses_only_the_matrix_for_each_new_load_and_previous_state() {
        let mut w = Workspace::default();
        let p = two_cells();
        compare_fresh(&mut w, &p, None, 1);
        let k = p.k_w_mk.to_vec();
        let changed = Problem {
            k_w_mk: &k,
            source_w_m3: &[1e4, 3e5],
            ambient_c: 19.,
            ..p
        };
        compare_fresh(&mut w, &changed, None, 1);
        let step = TimeStep {
            dt_s: 0.7,
            capacity_j_m3k: &[3.45e6, 1.6e6],
            previous_c: &[],
        };
        compare_fresh(&mut w, &p, Some(step), 2);
        let next = TimeStep {
            previous_c: &[26., 30., 32., 25., 28., 28.],
            ..step
        };
        compare_fresh(&mut w, &changed, Some(next), 2);
        let invalid = TimeStep {
            previous_c: &[f64::NAN; 6],
            ..next
        };
        assert!(matches!(
            w.solve(&p, Some(invalid), &mut || true),
            Err(Error::Invalid("previous temperature"))
        ));
        compare_fresh(&mut w, &p, Some(step), 2);
        // Returning to steady state replaces the only factor.
        compare_fresh(&mut w, &p, None, 3);
        compare_fresh(&mut w, &p, Some(next), 4);
    }

    #[test]
    fn workspace_rebuilds_for_every_matrix_input_even_on_the_same_size_mesh() {
        let mut w = Workspace::default();
        let mut p = two_cells();
        let mut step = TimeStep {
            dt_s: 1.,
            capacity_j_m3k: &[3.45e6, 1.6e6],
            previous_c: &[],
        };
        compare_fresh(&mut w, &p, Some(step), 1);
        p.x_m = &[0., 0.002, 0.004];
        compare_fresh(&mut w, &p, Some(step), 2);
        p.y_m = &[0., 0.003];
        compare_fresh(&mut w, &p, Some(step), 3);
        let k = [385., 2_f64.next_up()];
        p.k_w_mk = &k;
        compare_fresh(&mut w, &p, Some(step), 4);
        p.h_w_m2k[3] = 0.;
        compare_fresh(&mut w, &p, Some(step), 5);
        step.dt_s = step.dt_s.next_up();
        compare_fresh(&mut w, &p, Some(step), 6);
        step.capacity_j_m3k = &[3.45e6, 1.5e6];
        compare_fresh(&mut w, &p, Some(step), 7);
    }

    #[test]
    fn workspace_cancellation_and_failure_never_publish_partial_factors() {
        let p = two_cells();
        let mut w = Workspace::default();
        for warm in [false, true] {
            if warm {
                compare_fresh(&mut w, &p, None, 1);
            }
            for stop in 1..=4 {
                let mut calls = 0;
                let result = w.solve(&p, None, &mut || {
                    calls += 1;
                    calls != stop
                });
                assert_eq!(result.unwrap_err(), Error::Cancelled);
                assert_eq!(w.cached.is_some(), warm);
            }
        }
        let invalid = Problem {
            source_w_m3: &[0., f64::NAN],
            ..p
        };
        assert!(matches!(
            w.solve(&invalid, None, &mut || true),
            Err(Error::Invalid(_))
        ));
        compare_fresh(&mut w, &p, None, 1);
        // Finite inputs can still overflow during matrix assembly.
        let overflow = Problem {
            k_w_mk: &[f64::MAX, 1.],
            ..p
        };
        assert!(matches!(
            w.solve(&overflow, None, &mut || true),
            Err(Error::Numerical(_))
        ));
        assert!(w.cached.is_none());
        compare_fresh(&mut w, &p, None, 2);
    }

    #[test]
    fn workspace_solves_the_extended_mesh_within_a_separate_bounded_budget() {
        for (n, bw) in [(100_001, 1), (1, 257), (63_000, 120), (100_000, 80)] {
            assert!(matches!(Band::thermal(n, bw), Err(Error::MeshTooLarge)));
        }
        // 553 × 115 nodes with 116 upper diagonals. The one-shot solver
        // still rejects this workload. Uniform adiabatic heat gives 1 K/step.
        let x: Vec<_> = (0..553).map(|i| f64::from(i) * 0.0001).collect();
        let cells = 552 * 114;
        let p = Problem {
            x_m: &x,
            y_m: &x[..115],
            k_w_mk: &vec![5.; cells],
            source_w_m3: &vec![1e6; cells],
            ambient_c: 20.,
            h_w_m2k: [0.; 4],
        };
        let step = TimeStep {
            dt_s: 2.,
            capacity_j_m3k: &vec![2e6; cells],
            previous_c: &[],
        };
        assert_eq!(
            advance(&p, step, &mut || true).unwrap_err(),
            Error::MeshTooLarge
        );
        let mut w = Workspace::default();
        let mut state = Vec::new();
        for expected in [21., 22.] {
            let next = TimeStep {
                previous_c: &state,
                ..step
            };
            let field = w.solve(&p, Some(next), &mut || true).unwrap();
            assert_eq!(w.factorizations, 1);
            close(field.storage.unwrap().storage_w_m, field.source_w_m);
            state = field.temperature_c;
            for &t in &state {
                close(t, expected);
            }
        }
    }

    #[test]
    fn insulated_two_materials_heat_at_the_imposed_uniform_rate() {
        // Heating proportional to local heat capacity gives a spatially
        // uniform rise, even with a material interface and nonuniform mesh.
        let cv = [3.45e6, 1.6e6, 1.6e6, 3.45e6];
        let rate = 2.5;
        let p = Problem {
            x_m: &[0., 0.002, 0.01],
            y_m: &[0., 0.004, 0.014],
            k_w_mk: &[385., 2., 2., 385.],
            source_w_m3: &cv.map(|c| c * rate),
            ambient_c: 17.,
            h_w_m2k: [0.; 4],
        };
        let heat_capacity =
            3.45e6 * (2. * 4. + 8. * 10.) * 1e-6 + 1.6e6 * (8. * 4. + 2. * 10.) * 1e-6;
        let mut previous = Vec::new();
        let mut time = 0.;
        for dt_s in [0.01, 0.2, 1.5] {
            time += dt_s;
            let step = TimeStep {
                previous_c: &previous,
                dt_s,
                capacity_j_m3k: &cv,
            };
            let out = advance(&p, step, &mut || true).unwrap();
            for &t in &out.temperature_c {
                close(t, p.ambient_c + time * rate);
            }
            assert_eq!(out.outward_w_m, [0.; 4]);
            let storage = out.storage.unwrap();
            close(storage.storage_w_m, heat_capacity * rate);
            close(storage.stored_j_m, heat_capacity * rate * time);
            previous = out.temperature_c;
        }
    }

    #[test]
    fn insulated_diffusion_mode_decays_with_either_node_order() {
        // A cosine mode on a uniform insulated axis is an eigenvector of
        // the lumped 1D operator. Its constant transverse profile is exact
        // on an arbitrary Q1 mesh, including the two insulated end nodes.
        use std::f64::consts::PI;
        let (n, dx, k, cv, dt) = (8, 1.25e-3, 20., 2e6, 0.1);
        let nodes: Vec<_> = (0..=n).map(|i| i as f64 * dx).collect();
        let transverse = [0., 0.001, 0.004];
        let mode = |i: usize| (PI * i as f64 / n as f64).cos();
        let lambda = 4. * k / (cv * dx * dx) * (PI / (2. * n as f64)).sin().powi(2);
        for horizontal in [true, false] {
            let (x, y) = if horizontal {
                (&nodes[..], &transverse[..])
            } else {
                (&transverse[..], &nodes[..])
            };
            let p = Problem {
                x_m: x,
                y_m: y,
                k_w_mk: &vec![k; n * 2],
                source_w_m3: &vec![0.; n * 2],
                ambient_c: 20.,
                h_w_m2k: [0.; 4],
            };
            let component = |i| if horizontal { i % x.len() } else { i / x.len() };
            let previous: Vec<_> = (0..x.len() * y.len())
                .map(|i| 50. + 10. * mode(component(i)))
                .collect();
            let step = TimeStep {
                previous_c: &previous,
                dt_s: dt,
                capacity_j_m3k: &vec![cv; n * 2],
            };
            let field = advance(&p, step, &mut || true).unwrap();
            for (i, &t) in field.temperature_c.iter().enumerate() {
                close(t, 50. + 10. * mode(component(i)) / (1. + dt * lambda));
            }
            let storage = field.storage.unwrap();
            close(storage.storage_w_m, 0.);
            close(storage.stored_j_m, 30. * cv * 0.01 * 0.004);
        }
    }

    #[test]
    fn one_cell_cooling_is_first_order_in_time_and_releases_energy() {
        // The four equivalent nodes give the single thermal ODE C dT/dt =
        // -G (T - Ta). Refining time alone should recover its exponential.
        let p = Problem {
            x_m: &[0., 0.01],
            y_m: &[0., 0.01],
            k_w_mk: &[10.],
            source_w_m3: &[0.],
            ambient_c: 25.,
            h_w_m2k: [500.; 4],
        };
        let (capacity, conductance) = (2e6 * 0.01 * 0.01, 4. * 500. * 0.01);
        let mut previous_error = f64::INFINITY;
        for n in [8, 16, 32] {
            let dt_s = 10. / f64::from(n);
            let mut state = vec![85.; 4];
            for _ in 0..n {
                let step = TimeStep {
                    previous_c: &state,
                    dt_s,
                    capacity_j_m3k: &[2e6],
                };
                let next = advance(&p, step, &mut || true).unwrap();
                let rise = (state[0] - p.ambient_c) / (1. + dt_s * conductance / capacity);
                for &t in &next.temperature_c {
                    close(t, p.ambient_c + rise);
                }
                for watts in next.outward_w_m {
                    close(watts, conductance * rise * 0.25);
                }
                let storage = next.storage.unwrap();
                close(storage.stored_j_m, capacity * rise);
                close(storage.storage_w_m, -conductance * rise);
                state = next.temperature_c;
            }
            let error = state[0] - (25. + 60. * (-1.0_f64).exp());
            assert!(error > 0. && previous_error / error > 1.9);
            previous_error = error;
        }
    }

    #[test]
    fn constant_heating_approaches_the_steady_solution() {
        let p = Problem {
            x_m: &[0., 0.002, 0.004],
            y_m: &[0., 0.006],
            k_w_mk: &[200., 3.],
            source_w_m3: &[1e7, 0.],
            ambient_c: 22.,
            h_w_m2k: [0., 1000., 1500., 500.],
        };
        let target = solve(&p, &mut || true).unwrap();
        assert!(target.storage.is_none());
        let mut state = Vec::new();
        for _ in 0..24 {
            let step = TimeStep {
                previous_c: &state,
                dt_s: 10.,
                capacity_j_m3k: &[3.45e6, 1.6e6],
            };
            let next = advance(&p, step, &mut || true).unwrap();
            state = next.temperature_c;
        }
        for (&t, &end) in state.iter().zip(&target.temperature_c) {
            close(t, end);
        }
    }

    #[test]
    fn invalid_time_step_state_and_cancellation_are_rejected() {
        let p = Problem {
            x_m: &[0., 1.],
            y_m: &[0., 1.],
            k_w_mk: &[1.],
            source_w_m3: &[1.],
            ambient_c: 20.,
            h_w_m2k: [0.; 4],
        };
        let step = TimeStep {
            previous_c: &[],
            dt_s: 1.,
            capacity_j_m3k: &[1.],
        };
        for invalid in [
            TimeStep {
                previous_c: &[25.; 3],
                ..step
            },
            TimeStep {
                previous_c: &[f64::NAN; 4],
                ..step
            },
            TimeStep {
                previous_c: &[-274.; 4],
                ..step
            },
            TimeStep {
                capacity_j_m3k: &[],
                ..step
            },
            TimeStep {
                capacity_j_m3k: &[0.],
                ..step
            },
            TimeStep {
                capacity_j_m3k: &[-1.],
                ..step
            },
            TimeStep {
                capacity_j_m3k: &[f64::NAN],
                ..step
            },
            TimeStep { dt_s: 0., ..step },
            TimeStep { dt_s: -1., ..step },
            TimeStep {
                dt_s: f64::INFINITY,
                ..step
            },
        ] {
            assert!(matches!(
                advance(&p, invalid, &mut || true),
                Err(Error::Invalid(_))
            ));
        }
        for stop in 1..=4 {
            let mut calls = 0;
            let result = advance(&p, step, &mut || {
                calls += 1;
                calls != stop
            });
            assert_eq!(result.unwrap_err(), Error::Cancelled);
        }
    }

    #[test]
    fn uniformly_heated_slab_matches_parabola_on_nonuniform_grid() {
        let x = [0., 0.0004, 0.0023, 0.004, 0.007, 0.008];
        let y = [0., 0.003, 0.031, 0.05];
        let (q, k, h, length) = (1.8e6, 4., 500., 0.008);
        let p = Problem {
            x_m: &x,
            y_m: &y,
            k_w_mk: &[k; 15],
            source_w_m3: &[q; 15],
            ambient_c: 25.,
            h_w_m2k: [h, h, 0., 0.],
        };
        let field = solve(&p, &mut || true).unwrap();
        for row in field.temperature_c.chunks_exact(x.len()) {
            for (&node, &u) in row.iter().zip(&x) {
                let rise = q * length / (2. * h) + q * u * (length - u) / (2. * k);
                close(node, p.ambient_c + rise);
            }
        }
        close(field.source_w_m, 720.);
        for (value, exact) in field.outward_w_m.into_iter().zip([360., 360., 0., 0.]) {
            close(value, exact);
        }
    }

    #[test]
    fn two_materials_conserve_heat_across_interface_with_either_node_order() {
        // Heated copper backed by a passive insulating layer. All generated
        // heat exits through the outer insulation surface.
        let through = [0., 0.0004, 0.002, 0.003, 0.0037, 0.004];
        let along = [0., 0.03, 0.09];
        let (q, k_cu, k_ins, h, width, end) = (1e6, 385., 0.28, 500., 0.003, 0.004);
        for horizontal in [true, false] {
            let (x, y, edge) = if horizontal {
                (&through[..], &along[..], 1)
            } else {
                (&along[..], &through[..], 3)
            };
            let mut k = Vec::new();
            let mut heat = Vec::new();
            for &v in &y[..y.len() - 1] {
                for &u in &x[..x.len() - 1] {
                    let copper = (if horizontal { u } else { v }) < width;
                    k.push(if copper { k_cu } else { k_ins });
                    heat.push(if copper { q } else { 0. });
                }
            }
            let mut p = Problem {
                x_m: x,
                y_m: y,
                k_w_mk: &k,
                source_w_m3: &heat,
                ambient_c: 20.,
                h_w_m2k: [0.; 4],
            };
            p.h_w_m2k[edge] = h;
            let field = solve(&p, &mut || true).unwrap();
            for (i, &node) in field.temperature_c.iter().enumerate() {
                let z = if horizontal {
                    x[i % x.len()]
                } else {
                    y[i / x.len()]
                };
                let rise = q * width * (1. / h + (end - z.max(width)) / k_ins)
                    + q * (width.powi(2) - z.min(width).powi(2)) / (2. * k_cu);
                close(node, p.ambient_c + rise);
            }
            close(field.source_w_m, 270.);
            close(field.outward_w_m[edge], field.source_w_m);
        }
    }

    // Manufactured rise 100 (1-x²)(1-y²). Integrate the corresponding
    // volumetric source over each cell to obtain its mean density.
    fn two_dimensional_error(n: usize) -> (f64, f64) {
        let axis = |a, count| {
            (0..=count)
                .map(|i| a + i as f64 / count as f64)
                .collect::<Vec<_>>()
        };
        let x = axis(-0.375, n);
        let y = axis(-0.25, 2 * n);
        let k = 8.;
        let mean_square = |a: f64, b: f64| (a * a + a * b + b * b) / 3.;
        let mut heat = Vec::new();
        for ys in y.windows(2) {
            for xs in x.windows(2) {
                heat.push(200. * k * (2. - mean_square(xs[0], xs[1]) - mean_square(ys[0], ys[1])));
            }
        }
        let ends = [0.375, 0.625, 0.25, 0.75];
        let p = Problem {
            x_m: &x,
            y_m: &y,
            k_w_mk: &vec![k; heat.len()],
            source_w_m3: &heat,
            ambient_c: 20.,
            h_w_m2k: ends.map(|z| 2. * k * z / (1. - z * z)),
        };
        let field = solve(&p, &mut || true).unwrap();
        let mut max_err = 0_f64;
        for (i, &t) in field.temperature_c.iter().enumerate() {
            let (u, v) = (x[i % x.len()], y[i / x.len()]);
            let exact = p.ambient_c + 100. * (1. - u * u) * (1. - v * v);
            max_err = max_err.max((t - exact).abs());
        }
        let mut flux_err = 0_f64;
        for (i, &watts) in field.outward_w_m.iter().enumerate() {
            let axis = if i < 2 { &y } else { &x };
            let exact = 200. * k * ends[i] * (1. - mean_square(axis[0], axis[axis.len() - 1]));
            flux_err = flux_err.max((watts - exact).abs());
        }
        close(field.source_w_m, field.outward_w_m.iter().sum());
        println!(
            "{n} × {} cells, maximum nodal error {max_err:.7} K, maximum edge heat error {flux_err:.7} W/m",
            2 * n
        );
        (max_err, flux_err)
    }

    #[test]
    fn two_dimensional_temperature_and_edge_heat_converge_quadratically() {
        let mut previous = two_dimensional_error(8);
        for n in [16, 32] {
            let error = two_dimensional_error(n);
            assert!(previous.0 / error.0 > 3.7, "{previous:?} -> {error:?}");
            assert!(previous.1 / error.1 > 3.7, "{previous:?} -> {error:?}");
            previous = error;
        }
        assert!(previous.0 < 0.05 && previous.1 < 0.15, "{previous:?}");
    }

    #[test]
    fn unloaded_mesh_invalid_data_budget_and_cancellation() {
        let base = Problem {
            x_m: &[0., 1.],
            y_m: &[0., 1.],
            k_w_mk: &[1.],
            source_w_m3: &[0.],
            ambient_c: -5.,
            h_w_m2k: [0., 0., 1., 0.],
        };
        let field = solve(&base, &mut || true).unwrap();
        assert_eq!(field.temperature_c, [-5.; 4]);
        assert_eq!(field.outward_w_m, [0.; 4]);
        for p in [
            Problem { x_m: &[], ..base },
            Problem {
                y_m: &[1., 1.],
                ..base
            },
            Problem {
                x_m: &[0., f64::INFINITY],
                ..base
            },
            Problem {
                k_w_mk: &[0.],
                ..base
            },
            Problem {
                source_w_m3: &[f64::NAN],
                ..base
            },
            Problem {
                source_w_m3: &[],
                ..base
            },
            Problem {
                ambient_c: f64::NAN,
                ..base
            },
            Problem {
                h_w_m2k: [0.; 4],
                ..base
            },
            Problem {
                h_w_m2k: [1., -1., 0., 0.],
                ..base
            },
        ] {
            assert!(matches!(solve(&p, &mut || true), Err(Error::Invalid(_))));
        }
        let axis = (0..=256).map(f64::from).collect::<Vec<_>>();
        let large = Problem {
            x_m: &axis,
            y_m: &axis,
            k_w_mk: &vec![1.; 256 * 256],
            source_w_m3: &vec![0.; 256 * 256],
            ..base
        };
        assert_eq!(
            solve(&large, &mut || true).unwrap_err(),
            Error::MeshTooLarge
        );
        // Cancel before allocating, during assembly, factorization or back substitution.
        for stop in 1..=4 {
            let mut calls = 0;
            let result = solve(&base, &mut || {
                calls += 1;
                calls != stop
            });
            assert_eq!(result.unwrap_err(), Error::Cancelled);
        }
    }
}
