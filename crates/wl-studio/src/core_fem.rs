//! Isolated magnetic core at the prescribed peak of the voltage integral.
//! Quantities here are independent of leakage inductance and DAB load current.
use serde::{Deserialize, Serialize};
use wl_solver::core::{self, Profile};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Geometry {
    pub toroid: bool,
    pub diameter_mm: f64,
    pub wall_mm: f64,
    pub radius_mm: f64,
    pub gap_mm: f64,
    pub mesh_mm: f64,
}
impl Default for Geometry {
    fn default() -> Self {
        Self {
            toroid: false,
            diameter_mm: 60.,
            wall_mm: 30.,
            radius_mm: 6.,
            gap_mm: 0.,
            mesh_mm: 2.5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema: String,
    pub geometry: Geometry,
    pub window_mm: [f64; 2],
    pub area_mm2: f64,
    pub turns: u32,
    pub volts: f64,
    pub frequency_hz: f64,
    pub material: String,
}
#[derive(Debug, Serialize)]
pub struct Cell {
    pub ids: [usize; 3],
    pub air: bool,
    pub b_mt: [f64; 2],
    pub h_a_m: f64,
}
impl Cell {
    pub fn magnitude(&self) -> f64 {
        self.b_mt[0].hypot(self.b_mt[1])
    }
}
#[derive(Debug, Serialize)]
pub struct Output {
    pub points_mm: Vec<[f64; 2]>,
    pub az_wb_m: Vec<f64>,
    pub cells: Vec<Cell>,
    pub flux_wb: f64,
    pub depth_mm: f64,
    pub mean_mt: f64,
    pub max_core_mt: f64,
    pub mmf_at: f64,
    pub magnetizing_a: f64,
    pub secant_mh: f64,
    pub stored_mj: f64,
    pub iterations: usize,
    pub residual_a: f64,
}

/// Fixed topology for the entire Newton solve, in the same order as Output.
#[derive(Debug, Serialize)]
pub struct FrameMesh {
    pub points_mm: Vec<[f64; 2]>,
    pub cells: Vec<[usize; 3]>,
    pub air: Vec<bool>,
}
impl FrameMesh {
    fn from_mesh(mesh: &core::Mesh) -> Self {
        Self {
            points_mm: points_mm(mesh),
            cells: mesh.cells.iter().map(|cell| cell.ids).collect(),
            air: mesh.cells.iter().map(|cell| cell.air).collect(),
        }
    }
}
fn points_mm(mesh: &core::Mesh) -> Vec<[f64; 2]> {
    mesh.points.iter().map(|p| p.map(|v| v * 1e3)).collect()
}

/// Diagnostic snapshot of an accepted iterate. It may still fail the final
/// material range check. Only the successful Output is a solved field.
#[derive(Debug, Serialize)]
pub struct Frame {
    pub step: usize,
    pub residual_a: f64,
    pub tolerance_a: f64,
    /// Cell |B| in mT, including air. Reduced precision only for replay.
    pub magnitude_mt: Vec<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mesh: Option<FrameMesh>,
}

impl Input {
    pub fn dimensions(&self) -> ([f64; 2], f64) {
        let g = self.geometry;
        if g.toroid {
            ([g.diameter_mm; 2], g.diameter_mm * 0.5)
        } else {
            (self.window_mm, g.radius_mm)
        }
    }
    pub fn depth_mm(&self) -> f64 {
        self.area_mm2 / self.geometry.wall_mm
    }
    /// Material-independent mesh for previews and solid extrusion, SI units.
    pub fn mesh(&self) -> Result<core::Mesh, String> {
        self.profile()?.mesh().map_err(|e| {
            let msg = e.to_string();
            if msg.contains("mesh exceeds") {
                "磁芯网格超出计算预算，请增大磁芯网格步长".into()
            } else {
                msg
            }
        })
    }
    fn profile(&self) -> Result<Profile, String> {
        let g = self.geometry;
        let ([w, h], radius) = self.dimensions();
        if [w, h, radius, g.wall_mm, g.mesh_mm]
            .iter()
            .any(|t| !(0.01..=10000.).contains(t))
            || !(0.0..=10000.).contains(&g.gap_mm)
        {
            return Err("请检查磁芯尺寸和网格步长".into());
        }
        if g.toroid && g.gap_mm != 0. {
            return Err("环形模型只支持无气隙截面".into());
        }
        if radius * 2. > w.min(h) {
            return Err("内圆角半径不能超过窗口短边的一半".into());
        }
        if g.gap_mm > 0. && g.gap_mm >= h - 2. * radius {
            return Err("气隙需要小于右侧直段长度".into());
        }
        Ok(Profile {
            window: [w * 1e-3, h * 1e-3],
            radius: radius * 1e-3,
            wall: g.wall_mm * 1e-3,
            gap: g.gap_mm * 1e-3,
            step: g.mesh_mm * 1e-3,
        })
    }
    pub fn solve(&self) -> Result<Output, String> {
        self.solve_with_progress(|_, _, _| {})
    }
    /// Report (triangle count, Newton step, residual in A) starting at step 0.
    pub fn solve_with_progress(
        &self,
        mut progress: impl FnMut(usize, usize, f64),
    ) -> Result<Output, String> {
        self.solve_observed(|state| {
            progress(state.mesh.cells.len(), state.step, state.residual_a);
            true
        })
    }
    /// Emit the initial field (step 0, including topology), then every accepted
    /// Newton step. Return false from the callback to cancel the solve.
    pub fn solve_traced(&self, mut on_frame: impl FnMut(Frame) -> bool) -> Result<Output, String> {
        self.solve_observed(|state| {
            on_frame(Frame {
                step: state.step,
                residual_a: state.residual_a,
                tolerance_a: state.tolerance_a,
                magnitude_mt: state.magnitudes_t().map(|b| (b * 1000.) as f32).collect(),
                mesh: (state.step == 0).then(|| FrameMesh::from_mesh(state.mesh)),
            })
        })
    }
    pub(crate) fn solve_observed(
        &self,
        observe: impl FnMut(core::Iterate<'_>) -> bool,
    ) -> Result<Output, String> {
        if self.schema != "wl.core-fem.v1" {
            return Err("未知磁芯算例版本".into());
        }
        if self.material != "N87" {
            return Err("该材料缺少 B-H 拟合，磁芯场求解仅支持 N87".into());
        }
        let profile = self.profile()?;
        if !(1..=1000).contains(&self.turns)
            || !(1.0..=1e6).contains(&self.volts)
            || !(1.0..=1e7).contains(&self.frequency_hz)
            || !(1.0..=1e6).contains(&self.area_mm2)
        {
            return Err("磁芯激励或截面积无效".into());
        }
        let turns = f64::from(self.turns);
        let depth_mm = self.depth_mm();
        let flux_wb = self.volts / (4. * self.frequency_hz * turns);
        let mean_mt = flux_wb * 1e9 / self.area_mm2;
        let bh: Vec<_> = (0..=1200)
            .map(|i| {
                let h = f64::from(i) * 0.25;
                (wl_materials::n87_b_t(h).unwrap(), h)
            })
            .collect();
        if mean_mt > bh.last().unwrap().0 * 1e3 {
            return Err("平均磁通密度超出 N87 曲线，停止外推".into());
        }
        let result = core::solve_observed(profile, flux_wb / (depth_mm * 1e-3), &bh, observe)
            .map_err(|e| {
                let msg = e.to_string();
                if msg.contains("B exceeds") {
                    return "局部磁通密度超出 N87 曲线，停止外推".to_string();
                }
                if msg.contains("mesh exceeds") {
                    return "磁芯网格超出计算预算，请增大磁芯网格步长".to_string();
                }
                msg
            })?;
        let cells: Vec<_> = result
            .mesh
            .cells
            .iter()
            .zip(&result.field)
            .map(|(tri, x)| Cell {
                ids: tri.ids,
                air: tri.air,
                b_mt: x.b_t.map(|b| b * 1000.),
                h_a_m: x.h_amp_m,
            })
            .collect();
        let max_core_mt = cells
            .iter()
            .filter(|v| !v.air)
            .map(Cell::magnitude)
            .fold(0., f64::max);
        let magnetizing_a = result.mmf_at / turns;
        Ok(Output {
            points_mm: points_mm(&result.mesh),
            az_wb_m: result.az,
            cells,
            flux_wb,
            depth_mm,
            mean_mt,
            max_core_mt,
            mmf_at: result.mmf_at,
            magnetizing_a,
            secant_mh: turns * flux_wb * 1000. / magnetizing_a,
            stored_mj: result.energy_j_m * depth_mm,
            iterations: result.iterations,
            residual_a: result.residual_a,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Input {
        Input {
            schema: "wl.core-fem.v1".into(),
            geometry: Geometry::default(),
            window_mm: [22., 100.],
            area_mm2: 4000.,
            turns: 20,
            volts: 800.,
            frequency_hz: 50000.,
            material: "N87".into(),
        }
    }
    #[test]
    fn progress_includes_initial_and_final_residuals() {
        let mut input = example();
        let mut steps = Vec::new();
        let r = input
            .solve_with_progress(|cells, step, residual| steps.push((cells, step, residual)))
            .unwrap();
        assert!(r.iterations > 0);
        assert_eq!(steps.len(), r.iterations + 1);
        for (index, &(cells, step, residual)) in steps.iter().enumerate() {
            assert_eq!(cells, r.cells.len());
            assert_eq!(step, index);
            assert!(residual.is_finite() && residual >= 0.);
        }
        assert!(steps[0].2 > r.residual_a);
        assert_eq!(steps[r.iterations].2, r.residual_a);

        input.material = "N97".into();
        assert!(input
            .solve_with_progress(|_, _, _| panic!("invalid inputs have no Newton steps"))
            .is_err());
    }
    #[test]
    fn traced_fields_follow_actual_newton_iterates_including_air() {
        let mut input = example();
        input.geometry.gap_mm = 0.5;
        let mut frames = vec![];
        let output = input
            .solve_traced(|frame| {
                frames.push(frame);
                true
            })
            .unwrap();
        let mut residuals = vec![];
        let plain = input
            .solve_with_progress(|_, _, r| residuals.push(r))
            .unwrap();
        assert_eq!(output.az_wb_m, plain.az_wb_m);
        assert_eq!(frames.len(), output.iterations + 1);
        assert_eq!(frames.len(), residuals.len());
        let tolerance = (frames[0].residual_a * 1e-9).max(1e-11);
        for (i, frame) in frames.iter().enumerate() {
            assert_eq!(frame.step, i);
            assert_eq!(frame.residual_a, residuals[i]);
            assert_eq!(frame.tolerance_a, tolerance);
            assert_eq!(frame.residual_a <= tolerance, i == output.iterations);
            assert_eq!(frame.mesh.is_some(), i == 0);
            assert_eq!(frame.magnitude_mt.len(), output.cells.len());
            assert!(frame.magnitude_mt.iter().all(|b| b.is_finite() && *b >= 0.));
        }
        let mesh = frames[0].mesh.as_ref().unwrap();
        assert_eq!(mesh.points_mm, output.points_mm);
        assert_eq!(mesh.cells.len(), output.cells.len());
        assert_eq!(mesh.air.len(), output.cells.len());
        assert!(mesh.air.contains(&true));
        let last = frames.last().unwrap();
        assert_ne!(frames[0].magnitude_mt, last.magnitude_mt);
        assert!(serde_json::to_value(last).unwrap().get("mesh").is_none());
        for (i, cell) in output.cells.iter().enumerate() {
            assert_eq!(mesh.cells[i], cell.ids);
            assert_eq!(mesh.air[i], cell.air);
            assert_eq!(last.magnitude_mt[i], cell.magnitude() as f32);
        }
    }
    #[test]
    fn cancelled_trace_stops_at_callback_and_has_no_solution() {
        let mut steps = vec![];
        let err = example()
            .solve_traced(|frame| {
                steps.push(frame.step);
                frame.step < 1
            })
            .unwrap_err();
        assert_eq!(steps, [0, 1]);
        assert_eq!(err, "求解已取消");
    }
    #[test]
    fn nonlinear_toroid_against_ampere_integral() {
        // Fix MMF, independently integrate the continuous B(H) across the radius,
        // prescribe that flux, then recover the original MMF via the FE solution.
        let mut input = example();
        input.geometry.toroid = true;
        input.geometry.wall_mm = 20.;
        let expected = std::f64::consts::TAU * 0.03 * 120.;
        let dr = 0.02 / 10000.;
        let integral: f64 = (0..10000)
            .map(|i| {
                let radius = 0.03 + (f64::from(i) + 0.5) * dr;
                dr * wl_materials::n87_b_t(expected / (std::f64::consts::TAU * radius)).unwrap()
            })
            .sum();
        input.volts = 4. * input.frequency_hz * f64::from(input.turns) * integral * 0.2;
        let mut prev = f64::INFINITY;
        for h in [5., 2.5, 1.25] {
            input.geometry.mesh_mm = h;
            let r = input.solve().unwrap();
            let err = (r.mmf_at / expected - 1.).abs();
            println!("step {h}, mmf {:.8} vs {expected:.8}, relative err {err:.8}, iter {}, residual {:.3e}",r.mmf_at,r.iterations,r.residual_a);
            assert!(r.iterations > 0 && r.residual_a < 1e-7);
            assert!(r.stored_mj > 0. && r.stored_mj < 500. * r.mmf_at * r.flux_wb);
            assert!(err < prev);
            prev = err;
        }
        assert!(prev < 0.002);
    }
    #[test]
    fn rounded_frame_and_gap() {
        let mut input = example();
        let r = input.solve().unwrap();
        assert_eq!(r.mean_mt, 50.);
        assert!(r.max_core_mt > r.mean_mt);
        assert!(r.magnetizing_a > 0. && r.residual_a < 1e-7);
        input.geometry.gap_mm = 0.5;
        let g = input.solve().unwrap();
        assert!(g.magnetizing_a > r.magnetizing_a && g.secant_mh < r.secant_mh);
        assert!(g.cells.iter().any(|t| t.air));
        println!(
            "frame mmf {}, max {}mT, gap 0.5 mm mmf {}",
            r.mmf_at, r.max_core_mt, g.mmf_at
        );
        input.material = "N97".into();
        assert!(input.solve().is_err());
        input.material = "N87".into();
        input.volts = 8000.;
        assert!(input.solve().is_err());
    }
}
