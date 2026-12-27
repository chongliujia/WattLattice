//! Screening policies are independent of the physical solvers.
use wl_physics::{Dab, Window};
use wl_solver::{
    dab::{self, Target},
    fem,
};
pub use wl_types::Error;
use wl_types::{positive, Result};

pub fn screen(c: Dab, target_w: f64, limit_a: f64) -> Result<(&'static str, Target)> {
    positive(limit_a, "peak_limit_a")?;
    let solution = dab::for_power(c, target_w)?;
    let status = match solution {
        Target::NoBracket { .. } => "NO_PHASE_BRACKET",
        Target::Solved(p) if p.peak_a > limit_a => "PEAK_LIMIT",
        Target::Solved(_) => "PASS",
    };
    Ok((status, solution))
}

/// Each slice is a translationally invariant 2D problem over a prescribed length.
pub struct Section {
    pub coarse_h_per_m: f64,
    pub coarse_elements: usize,
    pub field: fem::Field,
}

pub fn section(window: &Window, step_m: f64) -> Result<Section> {
    section_with_progress(window, step_m, |_| {})
}

/// Reports the completed coarse grid before allocating the fine system.
pub fn section_with_progress(
    window: &Window,
    step_m: f64,
    mut coarse_done: impl FnMut(usize),
) -> Result<Section> {
    section_traced(
        window,
        step_m,
        |n| {
            coarse_done(n);
            true
        },
        |_, _, _| true,
    )
}

/// Report (fine grid, x in m, y in m) for each accepted mesh before assembly.
/// Either callback can cancel the study by returning false.
pub fn section_traced(
    window: &Window,
    step_m: f64,
    coarse_done: impl FnOnce(usize) -> bool,
    mut mesh: impl FnMut(bool, &[f64], &[f64]) -> bool,
) -> Result<Section> {
    let coarse = fem::solve_with_mesh(window, 2. * step_m, |x, y| mesh(false, x, y))?;
    let coarse_h_per_m = coarse.leakage_h_per_m;
    let coarse_elements = 2 * (coarse.x_m.len() - 1) * (coarse.y_m.len() - 1);
    drop(coarse);
    if !coarse_done(coarse_elements) {
        return Err(Error::Cancelled);
    }
    let field = fem::solve_with_mesh(window, step_m, |x, y| mesh(true, x, y))?;
    Ok(Section {
        coarse_h_per_m,
        coarse_elements,
        field,
    })
}
