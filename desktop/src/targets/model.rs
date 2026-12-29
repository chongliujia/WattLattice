//! Screen one DAB point on the current schematic and on the bare transformer.
use crate::{
    circuit::request,
    design::{Design, Project},
};
use wl_studio::circuit::sweep;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Targets {
    pub vin: f64,
    pub vout: f64,
    pub khz: f64,
    pub kw: f64,
    pub limit: f64,
    pub phase_deg: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Point {
    pub phase_deg: Option<f64>,
    pub peak_a: Option<f64>,
    pub rms_a: Option<f64>,
    pub pout_kw: Option<f64>,
    pub p90_kw: f64,
}

impl From<&sweep::Row> for Point {
    fn from(row: &sweep::Row) -> Self {
        Self {
            phase_deg: row.phase_deg,
            peak_a: row.peak_a,
            rms_a: row.rms_a,
            pout_kw: row.pout_w.map(|w| w * 1e-3),
            p90_kw: row.p90_w * 1e-3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Preview {
    pub circuit: Point,
    pub magnetic: Point,
    pub leakage_uh: f64,
    pub series_uh: f64,
    pub resistance_mohm: f64,
    pub peak_mt: f64,
}

/// Both the project wizard and the editor use the actual circuit solver's
/// single-point sweep so an unbracketed target still returns P(90°).
pub(crate) fn point(p: &Project) -> sweep::Input {
    let d = p.design;
    sweep::Input {
        schema: "wl.dab-sweep.v1".into(),
        circuit: request(p),
        vin_v: vec![d.vin],
        vout_v: vec![d.vout],
        frequency_khz: vec![d.khz],
        demand: vec![if p.circuit.manual_phase {
            p.circuit.phase_deg
        } else {
            d.kw
        }],
        charge: None,
        foil: None,
    }
}

impl Targets {
    pub fn from_project(p: &Project) -> Self {
        let d = p.design;
        Self {
            vin: d.vin,
            vout: d.vout,
            khz: d.khz,
            kw: d.kw,
            limit: d.limit,
            phase_deg: p.circuit.phase_deg,
        }
    }

    fn checked(self, p: &Project) -> Result<(Design, sweep::Input), String> {
        if !p.circuit.is_dab() {
            return Err("请先打开 DAB 原理图".into());
        }
        if !(0.001..=1e6).contains(&self.limit) {
            return Err("峰值限制应在 0.001 至 1000000 之间".into());
        }
        // In phase mode the circuit sweep only validates phase. Magnetics
        // still needs an independent, positive power target.
        if !(0.001..=1e6).contains(&self.kw) {
            return Err("目标功率 (kW)应在 0.001 至 1000000 之间".into());
        }
        let mut candidate = p.clone();
        candidate.design = Design {
            vin: self.vin,
            vout: self.vout,
            khz: self.khz,
            kw: self.kw,
            limit: self.limit,
            ..p.design
        };
        if candidate.circuit.manual_phase {
            candidate.circuit.phase_deg = self.phase_deg;
        }
        let input = point(&candidate);
        input.validate()?;
        candidate.design.check()?;
        Ok((candidate.design, input))
    }

    pub fn apply(self, p: &mut Project) -> Result<(), String> {
        let (design, input) = self.checked(p)?;
        p.design = design;
        p.circuit.phase_deg = input.circuit.graph.phase_deg;
        Ok(())
    }

    pub fn preview(self, p: &Project, mut active: impl FnMut() -> bool) -> Result<Preview, String> {
        let (design, mut input) = self.checked(p)?;
        let result = input.solve(|_, _| active())?;
        let circuit = Point::from(&result.rows[0]);
        let magnetic = if p.independent_dab() {
            // The default bridge has zero added L and R, in target-power mode.
            // Retain this exact winding window and ignore the comparison baseline.
            input.circuit.graph = Default::default();
            input.demand[0] = self.kw;
            Point::from(&input.solve(|_, _| active())?.rows[0])
        } else {
            circuit
        };
        Ok(Preview {
            circuit,
            magnetic,
            leakage_uh: result.leakage_uh,
            series_uh: result.series_uh,
            resistance_mohm: result.resistance_mohm,
            peak_mt: design.core_report()?.peak_mt,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wl_studio::circuit::{Graph, Kind};

    fn interleaved() -> Project {
        let (mut p, _) =
            Project::parse(include_bytes!("../../../fixtures/ac/loaded-gap.wlproj")).unwrap();
        p.circuit
            .parts
            .iter_mut()
            .find(|part| part.kind == Kind::Resistor)
            .unwrap()
            .value = 20.;
        p.measurement = Some(Default::default());
        p.sweep_settings =
            serde_json::from_str(r#"{"power":["340,400","160","60","10,12"]}"#).unwrap();
        p
    }

    #[test]
    fn edited_points_match_the_schematic_and_magnetic_solves_without_resetting_the_project() {
        for manual in [false, true] {
            let mut p = interleaved();
            p.circuit.manual_phase = manual;
            let mut expected = p.clone();
            let t = Targets {
                vin: 410.,
                vout: 165.,
                khz: 55.,
                kw: 12.,
                limit: 1.,
                phase_deg: -24.,
            };
            let v = t.preview(&p, || true).unwrap();
            assert_eq!(p, expected);
            t.apply(&mut p).unwrap();
            expected.design.vin = 410.;
            expected.design.vout = 165.;
            expected.design.khz = 55.;
            expected.design.kw = 12.;
            expected.design.limit = 1.;
            if manual {
                expected.circuit.phase_deg = -24.;
            }
            assert_eq!(p, expected);
            assert_eq!(
                Project::parse(&serde_json::to_vec(&p).unwrap()).unwrap().0,
                p
            );

            let c = request(&p).solve(|_| true).unwrap();
            assert_eq!(v.circuit.phase_deg, c.phase_deg);
            assert_eq!(v.circuit.peak_a, Some(c.peak_a));
            assert_eq!(v.circuit.rms_a, Some(c.rms_a));
            assert_eq!(v.circuit.pout_kw, c.pout_w.map(|w| w * 1e-3));
            assert_eq!(v.circuit.pout_kw.unwrap() < 0., manual);
            assert_eq!(v.series_uh, v.leakage_uh + 5.);
            assert_eq!(v.resistance_mohm, 20.);
            assert!(c.peak_a > t.limit);

            let m = p.design.solve().unwrap();
            assert_eq!(v.peak_mt, m.core.peak_mt);
            assert_eq!(v.leakage_uh, m.fem.leakage_uh);
            assert_eq!(v.magnetic.phase_deg, m.fem.phase_deg);
            assert_eq!(v.magnetic.peak_a, m.fem.peak_a);
            assert_eq!(v.magnetic.rms_a, m.fem.rms_a);
            assert!((v.magnetic.pout_kw.unwrap() - t.kw).abs() < 1e-9);
            assert!(v.magnetic.p90_kw > v.circuit.p90_kw);
        }
    }

    #[test]
    fn identical_points_and_unreachable_targets_preserve_the_bracket_endpoint() {
        let p = Project::default();
        let mut t = Targets::from_project(&p);
        let ok = t.preview(&p, || true).unwrap();
        assert_eq!(ok.circuit, ok.magnetic);
        t.kw = ok.circuit.p90_kw + 1.;
        let unreachable = t.preview(&p, || true).unwrap();
        assert_eq!(unreachable.circuit, unreachable.magnetic);
        assert_eq!(unreachable.circuit.p90_kw, ok.circuit.p90_kw);
        assert!(unreachable.circuit.phase_deg.is_none());
        assert!(unreachable.circuit.peak_a.is_none());
        assert!(unreachable.circuit.pout_kw.is_none());
    }

    #[test]
    fn added_impedance_can_leave_only_the_magnetic_target_in_range() {
        let p = interleaved();
        let mut t = Targets::from_project(&p);
        let initial = t.preview(&p, || true).unwrap();
        t.kw = (initial.circuit.p90_kw + initial.magnetic.p90_kw) / 2.;
        let v = t.preview(&p, || true).unwrap();
        assert!(v.circuit.pout_kw.is_none());
        assert!(v.circuit.p90_kw < t.kw);
        assert!((v.magnetic.pout_kw.unwrap() - t.kw).abs() < 1e-9);
        assert!(v.magnetic.p90_kw > t.kw);
    }

    #[test]
    fn invalid_edits_are_atomic_and_cancelled_previews_return_no_data() {
        let mut p = interleaved();
        p.circuit.manual_phase = true;
        let t = Targets {
            kw: 12.,
            ..Targets::from_project(&p)
        };
        assert!(t.preview(&p, || false).is_err());
        let before = p.clone();
        for bad in [
            Targets { vin: 0.9, ..t },
            Targets {
                vout: f64::NAN,
                ..t
            },
            Targets { khz: 10001., ..t },
            Targets { kw: 0., ..t },
            Targets {
                limit: f64::INFINITY,
                ..t
            },
            Targets {
                phase_deg: -91.,
                ..t
            },
        ] {
            let error = bad.apply(&mut p).unwrap_err();
            assert_eq!(p, before);
            assert_eq!(bad.preview(&p, || true).unwrap_err(), error);
            assert!(
                !crate::i18n::en(&error)
                    .chars()
                    .any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)),
                "{error}"
            );
        }
        p.circuit.wires.pop();
        assert!(t.apply(&mut p).is_err());
        p.circuit = Graph::rlc();
        assert!(t.apply(&mut p).is_err());
        assert_eq!(p.design, before.design);
    }
}
