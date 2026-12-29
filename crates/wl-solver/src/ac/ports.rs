//! Two-winding frame model for loaded harmonic studies.
//!
//! Both terminal currents are physical, positive into their dotted ends.
//! A positive ampere_turns block belongs to winding 0, a negative one to
//! winding 1. Each series turn carries its winding current in +z, so a
//! balanced load uses opposite primary and secondary current phasors.
//! All voltages and currents are RMS with exp(+jωt). No turns ratio is
//! applied to the matrix or the returned fields.
use super::{
    fringing::{cross_leg_b, export_az, Geometry},
    validate, Field, Mesh, Problem, C, MAX_TURNS,
};
use std::f64::consts::TAU;
use wl_physics::Window;
use wl_types::{positive, Error, Result};

#[derive(Debug)]
pub struct Pair {
    pub gapped: Port,
    pub closed: Port,
}

#[derive(Debug)]
pub struct Port {
    /// Terminal impedance (Ω), indexed by voltage row, then current column.
    /// Includes both foils and core magnetization on the specified length.
    pub z: [[C; 2]; 2],
    window: Window,
    frame: Geometry,
    mesh: Mesh,
    omega: f64,
    conductivity_s_m: f64,
    // Unit-primary and unit-secondary solutions in elimination order.
    // Only potentials and turn gradients are needed until currents are set.
    basis: [Vec<C>; 2],
}

#[derive(Debug)]
pub struct Excited {
    /// Actual RMS field. Integrated powers are per metre, as in ac::solve.
    pub field: Field,
    /// Complex RMS A_z in Wb/m, at mesh nodes with x varying fastest.
    pub az: Vec<[f64; 2]>,
    /// Magnitude of the complex average B_y across the intact left leg.
    pub b_rms_t: f64,
}

fn winding(sign: f64) -> usize {
    usize::from(sign < 0.)
}

/// Construct the two impedance matrices on the same conductor and frame
/// mesh. The reference frame fills the gap with core material. No external
/// branch is included. The field calculation uses zero A_z at the outer box.
pub fn build(
    w: &Window,
    frame: Geometry,
    frequency_hz: f64,
    conductivity_s_m: f64,
    resolution: usize,
    length_m: f64,
    mut active: impl FnMut() -> bool,
) -> Result<Pair> {
    positive(length_m, "winding length")?;
    frame.validate(w)?;
    let uniform = [conductivity_s_m; MAX_TURNS];
    let turns = uniform.get(..w.blocks.len()).ok_or(Error::MeshTooLarge)?;
    let delta = validate(w, frequency_hz, turns, conductivity_s_m, resolution)?;
    if w.blocks.iter().any(|t| t.ampere_turns == 0.) {
        return Err(Error::Invalid("each foil must belong to a winding"));
    }
    if !active() {
        return Err(Error::Cancelled);
    }
    let mesh = frame.mesh(w, delta, resolution)?;
    let omega = TAU * frequency_hz;
    let drive = [0, 1].map(|j| {
        w.blocks
            .iter()
            .map(|t| {
                if winding(t.ampere_turns) == j {
                    C::ONE
                } else {
                    C::ZERO
                }
            })
            .collect::<Vec<_>>()
    });
    let mut make = |mesh: Mesh, frame| {
        if !active() {
            return Err(Error::Cancelled);
        }
        let problem = Problem {
            w,
            omega,
            turn_conductivity_s_m: turns,
            frame: Some(frame),
        };
        let basis = problem.solve(&mesh, [&drive[0], &drive[1]], &mut active)?;
        let nodes = mesh.xs.len() * mesh.ny();
        let mut z = [[C::ZERO; 2]; 2];
        for (column, solution) in basis.iter().enumerate() {
            // E_z's imposed gradient for each foil is +jωq_t. Physical
            // terminal voltage is the sum for the turns in that winding.
            for (turn, &q) in w.blocks.iter().zip(&solution[nodes..]) {
                z[winding(turn.ampere_turns)][column] += C::new(0., omega * length_m) * q;
            }
        }
        // The stiffness and mass matrices are complex symmetric, so the
        // off-diagonal terms must agree without conjugation.
        let scale = z[0][0].norm().max(z[1][1].norm());
        if z.iter().flatten().any(|v| !v.is_finite())
            || z[0][0].re <= 0.
            || z[1][1].re <= 0.
            || (z[0][1] - z[1][0]).norm() > 1e-8 * scale
        {
            return Err(Error::Numerical("invalid winding impedance matrix"));
        }
        Ok(Port {
            z,
            window: w.clone(),
            frame,
            mesh,
            omega,
            conductivity_s_m,
            basis,
        })
    };
    Ok(Pair {
        gapped: make(mesh.clone(), frame)?,
        closed: make(mesh, Geometry { gap_m: 0., ..frame })?,
    })
}

impl Port {
    /// Reconstruct the field at specified terminal currents. Superposition
    /// applies to A_z and q_t, before computing magnitudes and power.
    pub fn evaluate(self, currents: [C; 2], mut active: impl FnMut() -> bool) -> Result<Excited> {
        if !currents.iter().all(|i| i.is_finite()) {
            return Err(Error::Invalid("non-finite winding current"));
        }
        if !active() {
            return Err(Error::Cancelled);
        }
        let [mut solution, other] = self.basis;
        for (a, b) in solution.iter_mut().zip(other) {
            *a = currents[0] * *a + currents[1] * b;
        }
        let drive: Vec<_> = self
            .window
            .blocks
            .iter()
            .map(|b| currents[winding(b.ampere_turns)])
            .collect();
        let uniform = [self.conductivity_s_m; MAX_TURNS];
        let problem = Problem {
            w: &self.window,
            omega: self.omega,
            turn_conductivity_s_m: &uniform[..drive.len()],
            frame: Some(self.frame),
        };
        let (field, potentials) = problem.integrate(self.mesh, solution, &drive, &mut active)?;
        let b_rms_t = cross_leg_b(&field, &potentials, self.frame.wall_m, self.window.height_m)?;
        let az = export_az(&field, &potentials, 1.)?;
        if !active() {
            return Err(Error::Cancelled);
        }
        Ok(Excited { field, az, b_rms_t })
    }
}

#[cfg(test)]
mod tests {
    use super::super::fringing::{
        self,
        tests::{sample, FRAME},
    };
    use super::*;

    const LENGTH: f64 = 0.15;
    const SIGMA: f64 = 58e6;
    const HZ: f64 = 50e3;

    fn pair(w: &Window) -> Pair {
        build(w, FRAME, HZ, SIGMA, 1, LENGTH, || true).unwrap()
    }

    #[test]
    fn open_secondary_reproduces_the_fixed_flux_solution() {
        let w = sample();
        let open = fringing::solve(&w, FRAME, HZ, SIGMA, 1, 0.053, || true).unwrap();
        let ports = pair(&w);
        for (p, r) in [(ports.gapped, open.gapped), (ports.closed, open.closed)] {
            let i = r.primary_rms_a;
            let result = p.evaluate([C::from(i), C::ZERO], || true).unwrap();
            assert!((result.b_rms_t - r.b_rms_t).abs() < 1e-12);
            assert!((result.field.loss_w_m / r.field.loss_w_m - 1.).abs() < 1e-8);
            assert_eq!(result.az, r.az);
            for (a, b) in result
                .field
                .turn_loss_w_m
                .iter()
                .zip(&r.field.turn_loss_w_m)
            {
                assert!((a / b - 1.).abs() < 1e-7);
            }
        }
    }

    #[test]
    fn complex_superposition_matches_direct_drive_and_terminal_power() {
        let w = sample();
        let ports = pair(&w);
        let current = [C::new(28., -5.), C::new(-56., 8.)];
        for p in [ports.gapped, ports.closed] {
            let z = p.z;
            assert!((z[0][1] - z[1][0]).norm() < 1e-10 * z[0][1].norm());
            assert!(z[0][1].im > 0.);
            let v = z.map(|r| r[0] * current[0] + r[1] * current[1]);
            let power = v[0] * current[0].conj() + v[1] * current[1].conj();
            let naive = z[0][0].re * current[0].norm_sqr() + z[1][1].re * current[1].norm_sqr();
            let drive: Vec<_> = w
                .blocks
                .iter()
                .map(|t| current[winding(t.ampere_turns)])
                .collect();
            let sigma = vec![SIGMA; drive.len()];
            let problem = Problem {
                w: &w,
                omega: TAU * HZ,
                turn_conductivity_s_m: &sigma,
                frame: Some(p.frame),
            };
            let [direct] = problem.solve(&p.mesh, [&drive], || true).unwrap();
            let (full, _) = problem
                .integrate(p.mesh.clone(), direct, &drive, || true)
                .unwrap();
            let field = p.evaluate(current, || true).unwrap().field;
            assert!(field.current_error < 1e-8 && field.balance_error < 1e-8);
            assert!((power.re / field.loss_w_m / LENGTH - 1.).abs() < 1e-8);
            assert!((power.im / field.reactive_var_m / LENGTH - 1.).abs() < 1e-8);
            // Independent port losses omit an appreciable cross term.
            assert!((power.re - naive).abs() > 0.01 * power.re);
            assert!((field.dc_w_m / full.dc_w_m - 1.).abs() < 1e-12);
            for (a, b) in field.cells.iter().zip(full.cells) {
                assert!((a.eddy_sq - b.eddy_sq).abs() < 1e-7 * a.eddy_sq.max(1.));
                assert!((a.j_sq - b.j_sq).abs() < 1e-7 * a.j_sq.max(1.));
            }
        }
    }

    #[test]
    fn reversing_winding_roles_permutes_the_matrix_and_preserves_fields() {
        let mut w = sample();
        w.blocks[0].y_m += 0.001;
        let p = pair(&w).gapped;
        for block in &mut w.blocks {
            block.ampere_turns *= -1.;
        }
        let s = pair(&w).gapped;
        for i in 0..2 {
            for j in 0..2 {
                assert_eq!(p.z[i][j], s.z[1 - i][1 - j]);
            }
        }
        let i = C::new(6., -2.);
        let a = p.evaluate([i, -2. * i], || true).unwrap();
        let b = s.evaluate([-2. * i, i], || true).unwrap();
        assert_eq!(a.az, b.az);
        assert_eq!(a.field.turn_loss_w_m, b.field.turn_loss_w_m);
        assert!(a.field.current_error < 1e-8);
    }

    #[test]
    fn invalid_input_cancellation_and_zero_drive() {
        let mut w = sample();
        for length in [0., f64::NAN] {
            assert!(matches!(
                build(&w, FRAME, HZ, SIGMA, 1, length, || panic!()),
                Err(Error::Invalid(_))
            ));
        }
        let mut checks = 0;
        let cancelled = build(&w, FRAME, HZ, SIGMA, 1, LENGTH, || {
            checks += 1;
            checks < 50
        });
        assert_eq!(cancelled.unwrap_err(), Error::Cancelled);
        let ports = pair(&w);
        let zero = ports.gapped.evaluate([C::ZERO; 2], || true).unwrap();
        assert_eq!(zero.field.loss_w_m, 0.);
        assert_eq!(zero.b_rms_t, 0.);
        assert!(zero
            .field
            .cells
            .iter()
            .all(|c| c.j_sq == 0. && c.eddy_sq == 0.));
        let failed = ports
            .closed
            .evaluate([C::new(0., f64::NAN), C::ONE], || panic!());
        assert!(matches!(failed, Err(Error::Invalid(_))));
        let cancelled = pair(&w).gapped.evaluate([C::ONE; 2], || false);
        assert_eq!(cancelled.unwrap_err(), Error::Cancelled);
        w.blocks[0].ampere_turns = 0.;
        w.blocks[1].ampere_turns = 2.;
        assert!(matches!(
            build(&w, FRAME, HZ, SIGMA, 1, LENGTH, || panic!()),
            Err(Error::Invalid(_))
        ));
    }
}
