//! Fixed regression fixtures, deliberately independent of the active transformer.
use serde_json::Value;
use std::fmt::Write;
use wl_physics::Dab;
use wl_project::Study;
use wl_solver::dab::Target;

#[derive(Debug)]
pub struct Prototype {
    pub name: &'static str,
    pub measured: f64,
    pub fem3d: f64,
    pub fem2d: f64,
    pub sections: Vec<(f64, f64)>,
}
pub fn prototypes() -> Result<Vec<Prototype>, String> {
    let refs: Value = serde_json::from_str(include_str!("../../../fixtures/mft/v1/reference.json"))
        .map_err(|e| e.to_string())?;
    let mut output = vec![];
    for (id, name, input) in [
        (
            "ferrite",
            "铁氧体",
            include_str!("../../../fixtures/mft/v1/ferrite.json"),
        ),
        (
            "nano",
            "纳米晶",
            include_str!("../../../fixtures/mft/v1/nanocrystalline.json"),
        ),
    ] {
        let study: Study = serde_json::from_str(input).map_err(|e| e.to_string())?;
        study.validate().map_err(|e| e.to_string())?;
        let Study::Window(window) = study else {
            return Err("expected window fixture".into());
        };
        let mut fem2d = 0.;
        let mut sections = Vec::new();
        for (i, (_, length, slice)) in window
            .sections(0.)
            .map_err(|e| e.to_string())?
            .slices
            .into_iter()
            .enumerate()
        {
            let r =
                wl_analysis::section(&slice, window.mesh_mm * 1e-3).map_err(|e| e.to_string())?;
            let fine = r.field.leakage_h_per_m * 1e6;
            fem2d += fine * length;
            sections.push((
                fine,
                refs[id]["paper_section_uh_per_m"][i]
                    .as_f64()
                    .ok_or("missing section")?,
            ));
        }
        output.push(Prototype {
            name,
            measured: refs[id]["measured_uh"]
                .as_f64()
                .ok_or("missing measurement")?,
            fem3d: refs[id]["fem_3d_uh"].as_f64().ok_or("missing FEM")?,
            fem2d,
            sections,
        });
    }
    Ok(output)
}
pub struct Case {
    pub id: String,
    pub status: &'static str,
    pub point: Target,
    pub actual_uh: f64,
}
pub struct Matrix {
    pub cases: Vec<Case>,
    pub csv: String,
}
pub fn matrix() -> Result<Matrix, String> {
    let study: Study = serde_json::from_str(include_str!("../../../fixtures/dab/v1/case.json"))
        .map_err(|e| e.to_string())?;
    study.validate().map_err(|e| e.to_string())?;
    let Study::Sweep(s) = study else {
        return Err("expected SPS fixture".into());
    };
    let mut cases = vec![];
    let mut csv=String::from("case_id,source,vin_v,ratio,frequency_hz,limit_a,Lnom_uH,L_scale,Lactual_uH,Rseries_mOhm,vout_V,target_kW,status,phase_deg,Pin_W,Pout_W,Rloss_W,Ipk_A,Irms_A,Iclosure_A,balance_W,P0_W,P90_W\n");
    for l in s.nominal_uh {
        for &scale in &s.scales_percent {
            let factor = f64::from(scale) / 100.;
            let actual_uh = f64::from(l) * factor;
            for &r in &s.resistance_mohm {
                for &v in &s.vout_v {
                    let c = Dab {
                        vin_v: s.vin_v,
                        vout_v: v.into(),
                        ratio: s.turns_ratio,
                        frequency_hz: s.frequency_hz,
                        series_h: actual_uh * 1e-6,
                        series_ohm: f64::from(r) * 1e-3,
                    };
                    for &power in &s.target_kw {
                        let id = format!("L{l:02}-S{scale:03}-R{r:02}-V{v}-P{power}");
                        let (status, point) =
                            wl_analysis::screen(c, f64::from(power) * 1000., s.peak_limit_a)
                                .map_err(|e| e.to_string())?;
                        write!(csv,"{id},simulation,{},{},{},{},{l},{factor},{actual_uh},{r},{v},{power},{status}",s.vin_v,s.turns_ratio,s.frequency_hz,s.peak_limit_a).unwrap();
                        match &point {
                            Target::NoBracket {
                                at_zero_w,
                                at_ninety_w,
                            } => writeln!(csv, ",,,,,,,,,{at_zero_w},{at_ninety_w}").unwrap(),
                            Target::Solved(p) => writeln!(
                                csv,
                                ",{},{},{},{},{},{},{},{},,",
                                p.phase_rad.to_degrees(),
                                p.pin_w,
                                p.pout_w,
                                p.loss_w,
                                p.peak_a,
                                p.rms_a,
                                p.closure_a,
                                p.balance_w
                            )
                            .unwrap(),
                        }
                        cases.push(Case {
                            id,
                            status,
                            point,
                            actual_uh,
                        });
                    }
                }
            }
        }
    }
    Ok(Matrix { cases, csv })
}
impl Case {
    pub fn metrics(&self) -> [Option<f64>; 3] {
        match &self.point {
            Target::Solved(p) => [
                Some(p.phase_rad.to_degrees()),
                Some(p.peak_a),
                Some(p.rms_a),
            ],
            _ => [None; 3],
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_pages() {
        let m = matrix().unwrap();
        assert_eq!(m.cases.len(), 324);
        assert_eq!(m.csv.lines().count(), 325);
        assert!(m.csv.lines().all(|r| r.split(',').count() == 23));
        assert_eq!(
            m.cases.iter().filter(|x| x.status == "PEAK_LIMIT").count(),
            5
        );
        assert_eq!(
            m.cases
                .iter()
                .filter(|x| x.status == "NO_PHASE_BRACKET")
                .count(),
            3
        );
        let refs = prototypes().unwrap();
        assert!((refs[0].fem2d - 40.8769132).abs() < 1e-6);
        assert!((refs[1].fem2d - 30.58334695).abs() < 1e-6);
    }
}
