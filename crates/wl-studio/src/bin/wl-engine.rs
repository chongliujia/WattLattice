//! Optional single-request adapter for external tools.
use std::io::{self, Read, Write};

fn main() -> io::Result<()> {
    let mut input = Vec::new();
    io::stdin()
        .take((wl_studio::REQUEST_LIMIT + 1) as u64)
        .read_to_end(&mut input)?;
    io::stdout().write_all(&wl_studio::evaluate(&input))
}
