//! Ordered winding sections. All sections of one side are connected in series.
//! The conductor type describes construction, not an AC resistance model.
use serde::{Deserialize, Serialize};

pub const MAX_LAYERS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Primary,
    Secondary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Conductor {
    Foil,
    Litz,
}

impl Conductor {
    pub fn label(self) -> &'static str {
        match self {
            Self::Foil => "铜箔",
            Self::Litz => "利兹线",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Winding {
    pub order: [Side; MAX_LAYERS],
    pub count: usize,
    pub primary: Conductor,
    pub secondary: Conductor,
}

impl Default for Winding {
    fn default() -> Self {
        let mut order = [Side::Primary; MAX_LAYERS];
        order[1] = Side::Secondary;
        Self {
            order,
            count: 2,
            primary: Conductor::Foil,
            secondary: Conductor::Foil,
        }
    }
}

impl Winding {
    pub fn set_sequence(&mut self, sequence: &[Side]) {
        let n = sequence.len().min(MAX_LAYERS);
        self.order.fill(Side::Primary);
        self.order[..n].copy_from_slice(&sequence[..n]);
        // Keep invalid lengths detectable by validation, never truncate a design silently.
        self.count = sequence.len();
    }
    pub fn sides(&self) -> &[Side] {
        &self.order[..self.count.min(MAX_LAYERS)]
    }
    pub fn sequence(&self) -> String {
        self.sides()
            .iter()
            .map(|s| if *s == Side::Primary { "P" } else { "S" })
            .collect::<Vec<_>>()
            .join("-")
    }
    pub fn conductor(self, side: Side) -> Conductor {
        match side {
            Side::Primary => self.primary,
            Side::Secondary => self.secondary,
        }
    }
    pub(crate) fn counts(&self, np: u32, ns: u32) -> Result<[u32; 2], String> {
        if !(2..=MAX_LAYERS).contains(&self.count) {
            return Err("绕组需要 2 至 8 层".into());
        }
        let p = self.sides().iter().filter(|&&s| s == Side::Primary).count() as u32;
        let s = self.count as u32 - p;
        if p == 0 || s == 0 {
            return Err("至少保留一层原边和一层副边".into());
        }
        if p > np || s > ns {
            return Err("每层至少一匝，请增加匝数或减少层数".into());
        }
        Ok([p, s])
    }
}
