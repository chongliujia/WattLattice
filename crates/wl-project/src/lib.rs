//! Strict versioned input boundary. Convert engineering units to SI before computing.
use serde::Deserialize;
use wl_physics::{Block, Window};
use wl_types::{nonnegative, positive, Error, Result};

#[derive(Deserialize, Debug)]
#[serde(tag = "schema", deny_unknown_fields)]
pub enum Study {
    #[serde(rename = "wl.window.v1")]
    Window(Transformer),
    #[serde(rename = "wl.sps-grid.v1")]
    Sweep(Sweep),
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Transformer {
    pub width_mm: f64,
    pub height_mm: f64,
    /// Inside window, partially enclosed sides, free ends (Eslamian et al. Fig. 8).
    pub path_mm: [f64; 3],
    pub layers: Vec<Layer>,
    pub mesh_mm: f64,
    pub secondary_offsets_mm: Vec<f64>,
    pub dab: Option<OperatingPoint>,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub thickness_mm: f64,
    pub gap_before_mm: f64,
    pub outside_gap_before_mm: Option<f64>,
    pub height_mm: f64,
    pub bottom_mm: f64,
    /// Positive for primary, negative for secondary. Magnitude is turn count.
    pub turns: i32,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct OperatingPoint {
    pub vin_v: f64,
    pub vout_v: f64,
    pub frequency_hz: f64,
    pub target_w: f64,
    pub peak_limit_a: f64,
    pub external_uh: f64,
    pub resistance_mohm: f64,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Sweep {
    pub vin_v: f64,
    pub turns_ratio: f64,
    pub frequency_hz: f64,
    pub peak_limit_a: f64,
    pub nominal_uh: Vec<u32>,
    pub scales_percent: Vec<u32>,
    pub resistance_mohm: Vec<u32>,
    pub vout_v: Vec<u32>,
    pub target_kw: Vec<u32>,
}

impl Study {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Window(t) => {
                positive(t.width_mm, "width_mm")?;
                positive(t.height_mm, "height_mm")?;
                positive(t.mesh_mm, "mesh_mm")?;
                positive(t.path_mm[0], "inside path_mm")?;
                for &length in &t.path_mm {
                    nonnegative(length, "path_mm")?;
                }
                if t.secondary_offsets_mm.is_empty() || t.secondary_offsets_mm.len() > 64 {
                    return Err(Error::Invalid("expected 1..64 secondary_offsets_mm"));
                }
                if let Some(op) = &t.dab {
                    positive(op.vin_v, "vin_v")?;
                    positive(op.vout_v, "vout_v")?;
                    positive(op.frequency_hz, "frequency_hz")?;
                    positive(op.target_w, "target_w")?;
                    positive(op.peak_limit_a, "peak_limit_a")?;
                    nonnegative(op.external_uh, "external_uh")?;
                    nonnegative(op.resistance_mohm, "resistance_mohm")?;
                }
                for &offset in &t.secondary_offsets_mm {
                    t.sections(offset)?;
                }
            }
            Self::Sweep(s) => {
                positive(s.vin_v, "vin_v")?;
                positive(s.turns_ratio, "turns_ratio")?;
                positive(s.frequency_hz, "frequency_hz")?;
                positive(s.peak_limit_a, "peak_limit_a")?;
                let mut count = 1;
                for (items, name, zero_allowed) in [
                    (&s.nominal_uh, "nominal_uh", false),
                    (&s.scales_percent, "scales_percent", false),
                    (&s.resistance_mohm, "resistance_mohm", true),
                    (&s.vout_v, "vout_v", false),
                    (&s.target_kw, "target_kw", false),
                ] {
                    if items.is_empty() || items.len() > 100_000 / count {
                        return Err(Error::Invalid("expected 1..100000 sweep cases"));
                    }
                    count *= items.len();
                    let keys: std::collections::BTreeSet<_> = items.iter().collect();
                    if keys.len() != items.len() || (!zero_allowed && items.contains(&0)) {
                        return Err(Error::Invalid(name));
                    }
                }
            }
        }
        Ok(())
    }
}

pub struct Sections {
    pub ratio: f64,
    pub slices: Vec<(&'static str, f64, Window)>,
}

impl Transformer {
    pub fn sections(&self, offset_mm: f64) -> Result<Sections> {
        if self.layers.len() > 64 || self.layers.iter().any(|l| l.turns == 0) {
            return Err(Error::Invalid("maximum 64 layers with nonzero turns"));
        }
        let np: f64 = self.layers.iter().map(|l| f64::from(l.turns.max(0))).sum();
        let ns: f64 = self.layers.iter().map(|l| -f64::from(l.turns.min(0))).sum();
        let ratio = np / ns;
        positive(
            ratio,
            "need both positive primary and negative secondary turns",
        )?;
        let (w, h) = (self.width_mm, self.height_mm);
        let mut slices = Vec::new();
        for (index, (name, left, right, vertical)) in [
            ("inside", 0., 0., 0.),
            ("side", 0., w, h / 2.),
            ("end", w, w, self.path_mm[2]),
        ]
        .into_iter()
        .enumerate()
        {
            let length = self.path_mm[index] * 1e-3;
            if length == 0.0 {
                continue;
            }
            let mut blocks = Vec::new();
            let mut x = 0.0;
            for l in &self.layers {
                let gap = if index == 0 {
                    l.gap_before_mm
                } else {
                    l.outside_gap_before_mm.unwrap_or(l.gap_before_mm)
                };
                nonnegative(gap, "gap_before_mm")?;
                nonnegative(l.bottom_mm, "bottom_mm")?;
                if l.bottom_mm + l.height_mm > h + 1e-10 {
                    return Err(Error::Invalid("layer height exceeds window"));
                }
                x += gap;
                let secondary = l.turns < 0;
                let pos = x + if secondary { offset_mm } else { 0. };
                if pos < 0. {
                    return Err(Error::Invalid("negative winding position"));
                }
                blocks.push(Block {
                    x_m: (pos + left) * 1e-3,
                    y_m: (l.bottom_mm + vertical) * 1e-3,
                    width_m: l.thickness_mm * 1e-3,
                    height_m: l.height_mm * 1e-3,
                    ampere_turns: f64::from(l.turns) * if secondary { ratio } else { 1. },
                });
                x += l.thickness_mm;
            }
            let window = Window {
                width_m: (w + left + right) * 1e-3,
                height_m: (h + 2. * vertical) * 1e-3,
                blocks,
            };
            window.validate()?;
            slices.push((name, length, window));
        }
        Ok(Sections { ratio, slices })
    }
}

pub mod bundle;
