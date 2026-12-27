//! Linear short-circuit winding blocks and rigid-bus DAB models. All dimensions in SI.
use wl_types::{nonnegative, positive, Error, Result};

pub const MU_0: f64 = 4.0e-7 * std::f64::consts::PI;

#[derive(Clone, Copy, Debug)]
pub struct Dab {
    pub vin_v: f64,
    pub vout_v: f64,
    /// Np / Ns
    pub ratio: f64,
    pub frequency_hz: f64,
    /// Total series inductance, referred to primary, including external L exactly once.
    pub series_h: f64,
    pub series_ohm: f64,
}

impl Dab {
    pub fn validate(&self) -> Result<()> {
        positive(self.vin_v, "vin_v")?;
        positive(self.vout_v, "vout_v")?;
        positive(self.ratio, "ratio")?;
        positive(self.frequency_hz, "frequency_hz")?;
        positive(self.series_h, "series_h")?;
        nonnegative(self.series_ohm, "series_ohm")
    }
}

/// Uniform rectangular current block. Ampere-turns refer to 1 A primary.
#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub x_m: f64,
    pub y_m: f64,
    pub width_m: f64,
    pub height_m: f64,
    pub ampere_turns: f64,
}

#[derive(Clone, Debug)]
pub struct Window {
    pub width_m: f64,
    pub height_m: f64,
    pub blocks: Vec<Block>,
}

impl Window {
    pub fn validate(&self) -> Result<()> {
        positive(self.width_m, "window width")?;
        positive(self.height_m, "window height")?;
        let mut net = 0.0;
        let mut total = 0.0;
        for (i, b) in self.blocks.iter().enumerate() {
            nonnegative(b.x_m, "block x")?;
            nonnegative(b.y_m, "block y")?;
            positive(b.width_m, "block width")?;
            positive(b.height_m, "block height")?;
            if b.width_m <= self.width_m * 1e-12 || b.height_m <= self.height_m * 1e-12 {
                return Err(Error::Invalid("winding below coordinate resolution"));
            }
            let right = b.x_m + b.width_m;
            let top = b.y_m + b.height_m;
            if right > self.width_m * (1.0 + 1e-12) || top > self.height_m * (1.0 + 1e-12) {
                return Err(Error::Invalid("winding outside window"));
            }
            for other in &self.blocks[..i] {
                let dx = right.min(other.x_m + other.width_m) - b.x_m.max(other.x_m);
                let dy = top.min(other.y_m + other.height_m) - b.y_m.max(other.y_m);
                if dx > self.width_m * 1e-12 && dy > self.height_m * 1e-12 {
                    return Err(Error::Invalid("overlapping winding blocks"));
                }
            }
            net += b.ampere_turns;
            total += b.ampere_turns.abs();
        }
        if !total.is_finite() || total == 0.0 || net.abs() > total * 1e-12 {
            return Err(Error::Invalid("need nonzero, balanced ampere-turns"));
        }
        Ok(())
    }
}
