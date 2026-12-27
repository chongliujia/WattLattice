//! Shared diagnostics. Engineering verdicts are separate from computation errors.
use std::fmt;

#[derive(Debug, PartialEq)]
pub enum Error {
    Invalid(&'static str),
    Numerical(&'static str),
    MeshTooLarge,
    Cancelled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => write!(f, "求解已取消"),
            Self::Invalid(s) => write!(f, "invalid input: {s}"),
            Self::Numerical(s) => write!(f, "numerical failure: {s}"),
            Self::MeshTooLarge => {
                write!(f, "mesh exceeds the band solver budget; increase mesh_mm")
            }
        }
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

pub fn positive(x: f64, field: &'static str) -> Result<()> {
    if x.is_finite() && x > 0.0 {
        Ok(())
    } else {
        Err(Error::Invalid(field))
    }
}

pub fn nonnegative(x: f64, field: &'static str) -> Result<()> {
    if x.is_finite() && x >= 0.0 {
        Ok(())
    } else {
        Err(Error::Invalid(field))
    }
}
