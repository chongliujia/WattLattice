use std::{env, fs, io::Write, path::Path, process::ExitCode};
use wl_physics::Dab;
use wl_project::{bundle, Study, Sweep, Transformer};
use wl_solver::dab::{waveform, Target};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const HELP: &str = "WattLattice · Offline simulation
  wl-cli validate <case.json>
  wl-cli run <case.json> --out <new-directory>
  wl-cli verify <run-directory>
  wl-cli dataset create <dab-sweep.json> --out <library.wldata>
  wl-cli dataset list <library.wldata>
  wl-cli dataset verify <library.wldata> <run-id>
  wl-cli dataset inspect <run-directory>
  wl-cli dataset replay <library.wldata> <run-id>
  wl-cli dataset reindex <library.wldata>";

fn dataset(args: &[String]) -> Result<()> {
    use wl_dataset as ds;
    let result = match args {
        [cmd, path, flag, root] if cmd == "create" && flag == "--out" => {
            serde_json::to_value(ds::create(Path::new(root), Path::new(path))?)?
        }
        [cmd, root] if cmd == "list" => serde_json::to_value(ds::list(Path::new(root))?)?,
        [cmd, root, id] if cmd == "verify" => {
            serde_json::to_value(ds::verify(Path::new(root), id)?)?
        }
        [cmd, path] if cmd == "inspect" => serde_json::to_value(ds::inspect(Path::new(path))?)?,
        [cmd, root, id] if cmd == "replay" => {
            serde_json::to_value(ds::replay(Path::new(root), id)?)?
        }
        [cmd, root] if cmd == "reindex" => serde_json::to_value(ds::reindex(Path::new(root))?)?,
        _ => return Err(HELP.into()),
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

fn execute(args: &[String]) -> Result<()> {
    match args {
        [] => {
            println!("{HELP}");
            Ok(())
        }
        [arg] if arg == "--help" || arg == "-h" => {
            println!("{HELP}");
            Ok(())
        }
        [cmd, args @ ..] if cmd == "dataset" => dataset(args),
        [cmd, dir] if cmd == "verify" => {
            bundle::verify(Path::new(dir))?;
            println!("Files verified: {dir}");
            Ok(())
        }
        [cmd, path] if cmd == "validate" => {
            let study: Study = serde_json::from_slice(&fs::read(path)?)?;
            study.validate()?;
            println!("Valid input: {path}");
            Ok(())
        }
        [cmd, path, flag, dir] if cmd == "run" && flag == "--out" => {
            let bytes = fs::read(path)?;
            let study: Study = serde_json::from_slice(&bytes)?;
            study.validate()?;
            let out = Path::new(dir);
            bundle::start(out, &bytes)
                .map_err(|e| format!("cannot create new run directory {dir}: {e}"))?;
            let model = match study {
                Study::Window(t) => {
                    window(&t, out)?;
                    "window-p1-v1"
                }
                Study::Sweep(s) => {
                    sweep(&s, out)?;
                    "sps-rl-v1"
                }
            };
            bundle::finish(out, model)?;
            println!("Simulation only · {dir}/manifest.json");
            Ok(())
        }
        _ => Err(HELP.into()),
    }
}

fn main() -> ExitCode {
    match execute(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("wl-cli: {e}");
            ExitCode::FAILURE
        }
    }
}

fn sweep(s: &Sweep, dir: &Path) -> Result<()> {
    let mut file = bundle::writer(dir, "sweep.csv")?;
    writeln!(file,"case_id,Lnom_uH,L_scale,Lactual_uH,Rseries_mOhm,vout_V,target_kW,status,phase_deg,Pin_W,Pout_W,Rloss_W,Ipk_A,Irms_A,Iclosure_A,balance_W,P0_W,P90_W")?;
    let mut counts = std::collections::BTreeMap::new();
    for &l in &s.nominal_uh {
        for &scale in &s.scales_percent {
            let factor = f64::from(scale) / 100.;
            let actual = f64::from(l) * factor;
            for &r in &s.resistance_mohm {
                for &v in &s.vout_v {
                    let c = Dab {
                        vin_v: s.vin_v,
                        vout_v: v.into(),
                        ratio: s.turns_ratio,
                        frequency_hz: s.frequency_hz,
                        series_h: actual * 1e-6,
                        series_ohm: f64::from(r) * 1e-3,
                    };
                    for &power in &s.target_kw {
                        let id = format!("L{l:02}-S{scale:03}-R{r:02}-V{v}-P{power}");
                        let (status, solution) =
                            wl_analysis::screen(c, f64::from(power) * 1000., s.peak_limit_a)?;
                        *counts.entry(status).or_insert(0) += 1;
                        write!(file, "{id},{l},{factor},{actual},{r},{v},{power},{status}")?;
                        match solution {
                            Target::NoBracket {
                                at_zero_w,
                                at_ninety_w,
                            } => writeln!(file, ",,,,,,,,,{at_zero_w},{at_ninety_w}")?,
                            Target::Solved(p) => writeln!(
                                file,
                                ",{},{},{},{},{},{},{},{},,",
                                p.phase_rad.to_degrees(),
                                p.pin_w,
                                p.pout_w,
                                p.loss_w,
                                p.peak_a,
                                p.rms_a,
                                p.closure_a,
                                p.balance_w
                            )?,
                        }
                    }
                }
            }
        }
    }
    file.flush()?;
    for (status, n) in counts {
        println!("{status}: {n}");
    }
    Ok(())
}

fn window(t: &Transformer, dir: &Path) -> Result<()> {
    let mut designs = bundle::writer(dir, "designs.csv")?;
    let mut sections = bundle::writer(dir, "sections.csv")?;
    let mut fields = bundle::writer(dir, "field.csv")?;
    let mut waves = bundle::writer(dir, "waveforms.csv")?;
    writeln!(designs,"design_id,offset_mm,leakage_uh,coarse_uh,ratio,series_uh,status,phase_deg,peak_a,rms_a,pout_w,p0_w,p90_w")?;
    writeln!(sections,"design_id,section,length_mm,coarse_uh_per_m,fine_uh_per_m,mesh_delta_pct,nodes,energy_error")?;
    writeln!(
        fields,
        "design_id,section,x0_m,y0_m,x1_m,y1_m,bx_se_t,by_se_t,bx_nw_t,by_nw_t"
    )?;
    writeln!(waves, "design_id,time_s,primary_a")?;
    for (id, &offset) in t.secondary_offsets_mm.iter().enumerate() {
        let geometry = t.sections(offset)?;
        let (mut coarse, mut leakage) = (0., 0.);
        for (name, length, w) in geometry.slices {
            let slice = wl_analysis::section(&w, t.mesh_mm * 1e-3)?;
            let f = slice.field;
            let fine = f.leakage_h_per_m;
            coarse += length * slice.coarse_h_per_m;
            leakage += length * fine;
            writeln!(
                sections,
                "{id},{name},{},{},{},{},{},{}",
                length * 1e3,
                slice.coarse_h_per_m * 1e6,
                fine * 1e6,
                (1. - slice.coarse_h_per_m / fine) * 100.,
                f.az.len(),
                f.energy_error
            )?;
            for (y, sy) in f.y_m.windows(2).enumerate() {
                for (x, sx) in f.x_m.windows(2).enumerate() {
                    let [[bx0, by0], [bx1, by1]] = f.flux(x, y);
                    writeln!(
                        fields,
                        "{id},{name},{},{},{},{},{bx0},{by0},{bx1},{by1}",
                        sx[0], sy[0], sx[1], sy[1]
                    )?;
                }
            }
        }
        let uh = leakage * 1e6;
        if !uh.is_finite() || uh <= 0.0 {
            return Err("invalid leakage inductance".into());
        }
        write!(
            designs,
            "{id},{offset},{uh},{},{}",
            coarse * 1e6,
            geometry.ratio
        )?;
        print!("Design {id}  offset {offset:+.2} mm  leakage {uh:.5} µH");
        if let Some(op) = &t.dab {
            let series_uh = uh + op.external_uh;
            let c = Dab {
                vin_v: op.vin_v,
                vout_v: op.vout_v,
                ratio: geometry.ratio,
                frequency_hz: op.frequency_hz,
                series_h: series_uh * 1e-6,
                series_ohm: op.resistance_mohm * 1e-3,
            };
            let (status, target) = wl_analysis::screen(c, op.target_w, op.peak_limit_a)?;
            print!("  {status}");
            write!(designs, ",{series_uh},{status}")?;
            match target {
                Target::Solved(p) => {
                    print!("  peak {:.3} A  RMS {:.3} A", p.peak_a, p.rms_a);
                    writeln!(
                        designs,
                        ",{},{},{},{},,",
                        p.phase_rad.to_degrees(),
                        p.peak_a,
                        p.rms_a,
                        p.pout_w
                    )?;
                    for (time, current) in waveform(c, &p) {
                        writeln!(waves, "{id},{time},{current}")?;
                    }
                }
                Target::NoBracket {
                    at_zero_w,
                    at_ninety_w,
                } => writeln!(designs, ",,,,,{at_zero_w},{at_ninety_w}")?,
            }
        } else {
            writeln!(designs, ",,FIELD_ONLY,,,,,,")?;
        }
        println!();
    }
    for f in [&mut designs, &mut sections, &mut fields, &mut waves] {
        f.flush()?;
    }
    Ok(())
}
