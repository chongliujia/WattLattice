//! Model-space geometry is shared by rendering, hit-testing, placement, and routing.
use super::*;

pub(super) fn large(k: Kind) -> bool {
    matches!(
        k,
        Kind::Source | Kind::Sink | Kind::Transformer | Kind::Primary | Kind::Secondary
    )
}

pub(super) fn centre(part: &Part) -> Pos2 {
    pos2(part.x, part.y)
}

pub(super) fn rotatable(k: Kind) -> bool {
    k.pins() == 2
}

pub(super) fn rotation(p: &Part) -> u8 {
    if rotatable(p.kind) {
        p.rotation % 4
    } else {
        0
    }
}

pub(super) fn vertical(p: &Part) -> bool {
    rotation(p) % 2 == 1
}

pub(super) fn rotated(v: Vec2, turns: u8) -> Vec2 {
    match turns % 4 {
        0 => v,
        1 => vec2(-v.y, v.x),
        2 => -v,
        _ => vec2(v.y, -v.x),
    }
}

pub(super) fn footprint(p: &Part) -> Rect {
    // Vertical devices keep the electrical centre on the wire. Reserve a
    // separate area to the right for upright designators and parameter text.
    let at = centre(p);
    let size = match p.kind {
        Kind::Junction => Vec2::splat(12.),
        Kind::Primary | Kind::Secondary => vec2(114., 198.),
        Kind::Transformer => vec2(106., 198.),
        Kind::Source | Kind::Sink if vertical(p) => vec2(136., 146.),
        Kind::Source | Kind::Sink => vec2(102., 198.),
        k if k.is_switch() && vertical(p) => {
            return Rect::from_min_max(at - vec2(38., 55.), at + vec2(72., 55.));
        }
        k if k.is_switch() => vec2(110., 112.),
        _ if vertical(p) => {
            return Rect::from_min_max(at - vec2(24., 46.), at + vec2(68., 46.));
        }
        _ => vec2(90., 86.),
    };
    Rect::from_center_size(at, size)
}

pub(super) fn facing(p: &Part, port: u8) -> Vec2 {
    let right = match p.kind {
        Kind::Junction => return Vec2::ZERO,
        Kind::Source => true,
        Kind::Sink => false,
        _ if p.kind.pins() == 4 => port >= 2,
        _ => port == 1,
    };
    rotated(vec2(if right { 1. } else { -1. }, 0.), rotation(p))
}

pub(super) fn terminal(p: &Part, port: u8) -> Pos2 {
    let reach = match p.kind {
        Kind::Source | Kind::Sink => 37.,
        Kind::Transformer => 51.,
        Kind::Primary | Kind::Secondary => 55.,
        Kind::Mosfet | Kind::Igbt => 46.,
        _ => 39.,
    };
    let dy = if large(p.kind) {
        if port.is_multiple_of(2) {
            -ROW
        } else {
            ROW
        }
    } else {
        0.
    };
    centre(p) + facing(p, port) * reach + rotated(vec2(0., dy), rotation(p))
}

pub(super) fn free(g: &Graph, part: &Part) -> bool {
    let r = footprint(part).expand(12.);
    g.parts
        .iter()
        .all(|p| p.id == part.id || !footprint(p).intersects(r))
}

// Grid first, with a small magnet radius to align terminals that are deliberately
// off-grid (e.g. transformer rows at ±54). Never snap a body back to itself.
pub(super) fn snap(g: &Graph, part: &mut Part, at: Pos2, grid: bool, scale: f32) {
    let coord = |v: f32| if grid { (v / PITCH).round() * PITCH } else { v };
    part.x = at.x;
    part.y = at.y;
    let mut threshold = Vec2::splat((8. / scale).clamp(4., 13.));
    let mut target = pos2(coord(at.x), coord(at.y));
    for other in g.parts.iter().filter(|v| v.id != part.id) {
        for a in 0..part.kind.pins() {
            for b in 0..other.kind.pins() {
                let delta = terminal(other, b) - terminal(part, a);
                let av = facing(part, a);
                let bv = facing(other, b);
                if av.x == 0. && bv.x == 0. && delta.x.abs() < threshold.x {
                    threshold.x = delta.x.abs();
                    target.x = at.x + delta.x;
                }
                if av.y == 0. && bv.y == 0. && delta.y.abs() < threshold.y {
                    threshold.y = delta.y.abs();
                    target.y = at.y + delta.y;
                }
            }
        }
    }
    part.x = target.x.clamp(-10000., 10000.);
    part.y = target.y.clamp(-10000., 10000.);
}
