//! Build a DAB project and screen its circuit operating point before saving.
//! Use the same window FEM and SPS model as the Circuits workspace. AC Loss
//! is a separate study, including on the interleaved gap example.
use crate::{circuit::request, design::Project, theme::DEFAULT_FONT};
use std::sync::OnceLock;
use wl_studio::circuit::{sweep, Kind};

// Same total as wl_studio::ac::FoilWindow::prepare.
const FOIL_TURNS: u32 = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Preset {
    Standard,
    Interleaved,
}

impl Preset {
    fn base(self) -> Project {
        static INTERLEAVED: OnceLock<Project> = OnceLock::new();
        match self {
            Self::Standard => Project::default(),
            Self::Interleaved => INTERLEAVED
                .get_or_init(|| {
                    Project::parse(include_bytes!("../../../fixtures/ac/loaded-gap.wlproj"))
                        .expect("valid bundled DAB gap example")
                        .0
                })
                .clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Specs {
    pub preset: Preset,
    pub vin: f64,
    pub vout: f64,
    pub khz: f64,
    pub kw: f64,
    pub limit: f64,
    pub np: u32,
    pub ns: u32,
    pub external_uh: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct Preview {
    pub peak_mt: f64,
    pub leakage_uh: f64,
    pub series_uh: f64,
    pub p90_kw: f64,
    pub phase_deg: Option<f64>,
    pub peak_a: Option<f64>,
    pub rms_a: Option<f64>,
    pub alternative: Option<Alternative>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Alternative {
    pub ns: u32,
    pub rms_a: f64,
    pub peak_a: f64,
}

fn point(p: &Project) -> sweep::Input {
    let d = p.design;
    sweep::Input {
        schema: "wl.dab-sweep.v1".into(),
        circuit: request(p),
        vin_v: vec![d.vin],
        vout_v: vec![d.vout],
        frequency_khz: vec![d.khz],
        demand: vec![d.kw],
        charge: None,
        foil: None,
    }
}

impl Specs {
    pub fn preset(preset: Preset) -> Self {
        let project = preset.base();
        let d = project.design;
        let (external_uh, _) = project
            .circuit
            .dab_series(d.np as f64 / d.ns as f64)
            .expect("wired DAB preset");
        Self {
            preset,
            vin: d.vin,
            vout: d.vout,
            khz: d.khz,
            kw: d.kw,
            limit: d.limit,
            np: d.np,
            ns: d.ns,
            external_uh,
        }
    }

    pub fn project(self, font: u8) -> Result<Project, String> {
        if !matches!(font, 12 | 13 | 14 | 16) {
            return Err("工程字号无效".into());
        }
        if self.np.saturating_add(self.ns) > FOIL_TURNS {
            return Err("当前交流模型最多支持 128 匝铜箔".into());
        }
        if !(0.001..=1e6).contains(&self.limit) {
            return Err("峰值限制应在 0.001 至 1000000 之间".into());
        }
        if !(0.0..=1e9).contains(&self.external_uh) {
            return Err("外接电感应在 0 至 1000000000 之间".into());
        }
        let mut p = self.preset.base();
        p.font = font;
        p.overview = true;
        p.ac_mode = false;
        let d = &mut p.design;
        d.vin = self.vin;
        d.vout = self.vout;
        d.khz = self.khz;
        d.kw = self.kw;
        d.limit = self.limit;
        d.np = self.np;
        d.ns = self.ns;
        p.circuit
            .parts
            .iter_mut()
            .find(|part| part.kind == Kind::Inductor)
            .expect("DAB preset has primary series inductor")
            .value = self.external_uh;
        // Let the sweep report the exact out-of-range electrical field
        // before the general magnetic geometry check.
        point(&p).validate()?;
        p.design.check()?;
        p.reference = p.design;
        if p.design.max_gap() >= 2. {
            p.reference.gap = 2.;
        }
        Ok(p)
    }

    pub fn preview(self, mut active: impl FnMut() -> bool) -> Result<Preview, String> {
        let mut project = self.project(DEFAULT_FONT)?;
        let result = point(&project).solve(|_, _| active())?;
        let core = wl_materials::evaluate(&wl_materials::Input {
            schema: "wl.core.v1".into(),
            material: format!("{:?}", project.design.grade),
            area_mm2: project.design.area,
            mass_kg: project.design.mass,
            turns: self.np,
            volts: self.vin,
            frequency_hz: self.khz * 1000.,
        })?;
        let row = &result.rows[0];
        let mut view = Preview {
            peak_mt: core.peak_mt,
            leakage_uh: result.leakage_uh,
            series_uh: result.series_uh,
            p90_kw: row.p90_w * 1e-3,
            phase_deg: row.phase_deg,
            peak_a: row.peak_a,
            rms_a: row.rms_a,
            alternative: None,
        };
        // Try the neighbours of the entered value and the integers either side
        // of voltage matching. Each candidate gets its own FEM solve. Keep a
        // passing design unless the RMS reduction is at least one percent.
        let max_ns = FOIL_TURNS - self.np;
        let matched = (f64::from(self.np) * self.vout / self.vin).clamp(1., f64::from(max_ns));
        let mut turns = [
            self.ns - 1,
            self.ns + 1,
            matched.floor() as u32,
            matched.ceil() as u32,
        ];
        turns.sort_unstable();
        for (i, &ns) in turns.iter().enumerate() {
            if ns == 0 || ns == self.ns || ns > max_ns || (i > 0 && turns[i - 1] == ns) {
                continue;
            }
            project.design.ns = ns;
            project.design.check()?;
            let mut canceled = false;
            let trial = point(&project).solve(|_, _| {
                canceled = !active();
                !canceled
            });
            if canceled {
                return Err("求解已取消".into());
            }
            let Ok(trial) = trial else { continue };
            let candidate = &trial.rows[0];
            let (Some(rms_a), Some(peak_a)) = (candidate.rms_a, candidate.peak_a) else {
                continue;
            };
            if peak_a <= self.limit
                && (row.status != "PASS" || row.rms_a.is_some_and(|v| rms_a <= v * 0.99))
                && view.alternative.is_none_or(|prev| rms_a < prev.rms_a)
            {
                view.alternative = Some(Alternative { ns, rms_a, peak_a });
            }
        }
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_preserve_the_project_operating_point_and_reference() {
        for preset in [Preset::Standard, Preset::Interleaved] {
            let s = Specs::preset(preset);
            let p = s.project(16).unwrap();
            let base = preset.base();
            assert_eq!(p.design, base.design);
            assert_eq!(p.circuit, base.circuit);
            assert_eq!((p.fringing, p.ac), (base.fringing, base.ac));
            assert!(p.overview && !p.circuit_mode && !p.ac_mode && p.font == 16);
            let mut reference = p.design;
            reference.gap = 2.;
            assert_eq!(p.reference, reference);
            assert_eq!(
                Project::parse(&serde_json::to_vec(&p).unwrap()).unwrap().0,
                p
            );
            let v = s.preview(|| true).unwrap();
            let run = request(&p).solve(|_| true).unwrap();
            assert_eq!(run.peak_a, v.peak_a.unwrap());
            assert_eq!(run.phase_deg, v.phase_deg);
            assert_eq!(run.leakage_uh, Some(v.leakage_uh));
            assert_eq!(v.series_uh, v.leakage_uh + s.external_uh);
            assert_eq!(v.peak_mt, p.design.solve().unwrap().core.peak_mt);
        }
    }

    #[test]
    fn suggestions_are_resolved_at_the_same_demand_and_respect_the_limit() {
        let base = Specs::preset(Preset::Standard);
        for ns in [base.ns, 20] {
            let s = Specs { ns, ..base };
            let v = s.preview(|| true).unwrap();
            let a = v.alternative.unwrap();
            assert_ne!(a.ns, ns);
            assert_eq!(v.p90_kw < s.kw, ns == 20);
            assert_eq!(v.phase_deg.is_none(), ns == 20);
            assert!(v.rms_a.is_none_or(|i| a.rms_a <= i * 0.99));
            let p = Specs { ns: a.ns, ..s }.project(13).unwrap();
            let actual = request(&p).solve(|_| true).unwrap();
            assert_eq!(actual.peak_a, a.peak_a);
            assert_eq!(actual.rms_a, a.rms_a);
            assert_eq!(actual.status, "PASS");
            assert!((actual.pout_w.unwrap() - s.kw * 1000.).abs() < 1e-6);
        }
        let over = Specs { limit: 1., ..base }.preview(|| true).unwrap();
        assert!(over.peak_a.unwrap() > 1. && over.alternative.is_none());
    }

    #[test]
    fn invalid_or_cancelled_plans_cannot_produce_a_preview() {
        let s = Specs::preset(Preset::Interleaved);
        for bad in [
            Specs { np: 1, ..s },
            Specs { ns: 0, ..s },
            Specs { ns: 117, ..s },
            Specs { np: u32::MAX, ..s },
            Specs { vin: f64::NAN, ..s },
            Specs { vout: 0., ..s },
            Specs { khz: 10001., ..s },
            Specs { kw: -1., ..s },
            Specs {
                limit: f64::INFINITY,
                ..s
            },
            Specs {
                external_uh: -0.1,
                ..s
            },
        ] {
            let error = bad.project(13).unwrap_err();
            assert!(crate::i18n::en(&error).is_ascii(), "{error}");
            assert_eq!(error, bad.preview(|| true).unwrap_err());
        }
        assert!(s.preview(|| false).is_err());
        let mut steps = 0;
        point(&s.project(13).unwrap())
            .solve(|_, _| {
                steps += 1;
                true
            })
            .unwrap();
        let mut completed = 0;
        assert!(s
            .preview(|| {
                completed += 1;
                completed <= steps
            })
            .is_err());
    }
}
