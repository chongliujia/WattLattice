use super::*;

// Route around all component and text envelopes, including the two endpoint
// bodies. A lane on a clearance boundary is legal, a turn through a body is not.
pub(super) fn clear(a: Pos2, b: Pos2, obstacles: &[Rect]) -> bool {
    obstacles.iter().all(|r| {
        a.x.max(b.x) <= r.left()
            || a.x.min(b.x) >= r.right()
            || a.y.max(b.y) <= r.top()
            || a.y.min(b.y) >= r.bottom()
    })
}

pub(super) fn obstacles(g: &Graph, wire: Wire) -> Vec<Rect> {
    g.parts
        .iter()
        .filter(|p| p.kind != Kind::Junction || (p.id != wire.a.part && p.id != wire.b.part))
        .map(|p| footprint(p).expand(6.))
        .collect()
}

// Reserve the straight paths out of a junction before choosing elbows. A
// shortcut along another lead creates a false T away from the junction dot.
fn shared_lead(g: &Graph, wire: Wire, pin: Pin, origin: Pos2, dir: Vec2) -> bool {
    branch(g, pin)
        && g.wires.iter().any(|w| {
            if *w == wire {
                return false;
            }
            let other = if w.a == pin {
                w.b
            } else if w.b == pin {
                w.a
            } else {
                return false;
            };
            let Some(p) = get_part(g, other) else {
                return false;
            };
            let lead = terminal(p, other.port) - origin;
            (lead.x == 0. || lead.y == 0.) && dir.dot(lead) > 0.
        })
}

pub(super) fn route(g: &Graph, wire: Wire, obstacles: &[Rect]) -> Option<Vec<Pos2>> {
    let end = |pin: Pin| {
        let p = get_part(g, pin)?;
        let tip = terminal(p, pin.port);
        let r = footprint(p).expand(6.);
        let dir = facing(p, pin.port);
        let mut exit = tip;
        if dir.x != 0. {
            exit.x = if dir.x < 0. { r.left() } else { r.right() };
        }
        if dir.y != 0. {
            exit.y = if dir.y < 0. { r.top() } else { r.bottom() };
        }
        Some((tip, exit))
    };
    let (a, u) = end(wire.a)?;
    let (b, v) = end(wire.b)?;
    let mut line = vec![a, u];
    let mid = u.lerp(v, 0.5);
    let x_first = pos2(v.x, u.y);
    let y_first = pos2(u.x, v.y);
    if (u.x == v.x || u.y == v.y) && clear(u, v, obstacles) {
        // Direct lead.
    } else if let Some([s, t]) = [
        [x_first, x_first],
        [y_first, y_first],
        [pos2(mid.x, u.y), pos2(mid.x, v.y)],
        [pos2(u.x, mid.y), pos2(v.x, mid.y)],
    ]
    .into_iter()
    .filter(|[s, t]| clear(u, *s, obstacles) && clear(*s, *t, obstacles) && clear(*t, v, obstacles))
    .min_by_key(|[s, t]| {
        // Count all turns, including those at the body exits.
        let mut turns = 0;
        let mut old = None;
        let mut first = Vec2::ZERO;
        let mut last = Vec2::ZERO;
        for pair in [a, u, *s, *t, v, b].windows(2) {
            let dir = pair[1] - pair[0];
            if dir != Vec2::ZERO {
                let horizontal = dir.x != 0.;
                if old.is_some_and(|last| last != horizontal) {
                    turns += 1;
                }
                old = Some(horizontal);
                if first == Vec2::ZERO {
                    first = dir;
                }
                last = dir;
            }
        }
        // Keep both rails aligned at the supply's clearance boundary. For
        // ordinary parts a centred pair of elbows is easier to follow.
        let overlaps =
            shared_lead(g, wire, wire.a, a, first) || shared_lead(g, wire, wire.b, b, -last);
        let off_rail = |pin: Pin, offset: Vec2| {
            get_part(g, pin).is_some_and(|p| {
                matches!(p.kind, Kind::Source | Kind::Sink) && facing(p, pin.port).dot(offset) != 0.
            })
        };
        (
            overlaps,
            turns,
            off_rail(wire.a, *s - u) || off_rail(wire.b, *t - v),
            s == t,
        )
    }) {
        line.extend([s, t]);
    } else {
        line.extend(detour(u, v, obstacles));
    }
    line.extend([v, b]);
    line.dedup();
    Some(line)
}

// Irregular user layouts can require several elbows. Search only break lines
// through obstacle edges and terminals. Prefer short routes with few bends.
fn detour(a: Pos2, b: Pos2, obstacles: &[Rect]) -> Vec<Pos2> {
    use std::{cmp::Reverse, collections::BinaryHeap};
    let mut xs = vec![a.x, b.x];
    let mut ys = vec![a.y, b.y];
    for r in obstacles {
        xs.extend([r.left(), r.right()]);
        ys.extend([r.top(), r.bottom()]);
    }
    for axis in [&mut xs, &mut ys] {
        axis.sort_by(f32::total_cmp);
        axis.dedup();
    }
    let n = xs.len();
    let index = |v: Pos2| {
        ys.iter().position(|&y| y == v.y).unwrap() * n + xs.iter().position(|&x| x == v.x).unwrap()
    };
    let pt = |i: usize| pos2(xs[i % n], ys[i / n]);
    let start = index(a);
    let end = index(b);
    let mut costs = vec![f32::INFINITY; n * ys.len()];
    let mut previous = vec![start; costs.len()];
    let mut queue = BinaryHeap::new();
    costs[start] = 0.;
    queue.push(Reverse((0u32, start)));
    while let Some(Reverse((_, i))) = queue.pop() {
        if i == end {
            let mut route = vec![];
            let mut j = end;
            while j != start {
                route.push(pt(j));
                j = previous[j];
            }
            route.reverse();
            return route;
        }
        let x = i % n;
        for j in [
            i.checked_sub(n),
            i.checked_sub(1).filter(|_| x > 0),
            (i + n < costs.len()).then_some(i + n),
            (x + 1 < n).then_some(i + 1),
        ]
        .into_iter()
        .flatten()
        {
            let s = pt(i);
            let t = pt(j);
            let bend = if i != start && (previous[i] % n == x) != (j % n == x) {
                18.
            } else {
                0.
            };
            let next = costs[i] + s.distance(t) + bend;
            if next < costs[j] && clear(s, t, obstacles) {
                previous[j] = i;
                costs[j] = next;
                let estimate = next + (t.x - b.x).abs() + (t.y - b.y).abs();
                queue.push(Reverse((estimate.to_bits(), j)));
            }
        }
    }
    // A malformed imported drawing may contain overlapping components.
    vec![pos2(a.x, b.y)]
}

pub(super) type Paths = Vec<(Wire, Vec<Pos2>)>;

pub(super) fn path(g: &Graph, w: Wire, v: View) -> Option<Vec<Pos2>> {
    let line = route(g, w, &obstacles(g, w))?;
    Some(line.into_iter().map(|pt| v.screen(pt)).collect())
}

pub(super) fn routes(g: &Graph, v: View) -> Paths {
    g.wires
        .iter()
        .filter_map(|&w| Some((w, path(g, w, v)?)))
        .collect()
}

// Project a dropped junction onto exactly one lead. A nearby crossing is
// not an implicit connection to the other net.
pub(super) fn on_wire(g: &Graph, part: &mut Part, v: View) -> Option<Wire> {
    if part.kind != Kind::Junction || g.wires.len() >= 128 {
        return None;
    }
    let pt = centre(part);
    let mut nearest = None;
    let mut distance = (v.scale * 9.).clamp(6., 12.) / v.scale;
    // Stay in model coordinates for exact alignment, even at fractional zoom.
    // The most recently painted wire wins ties at a crossing.
    for &wire in g.wires.iter().rev() {
        let Some(points) = route(g, wire, &obstacles(g, wire)) else {
            continue;
        };
        for edge in points.windows(2) {
            let projection = Rect::from_two_pos(edge[0], edge[1]).clamp(pt);
            if projection.x.abs().max(projection.y.abs()) <= 10000.
                && pt.distance(projection) < distance
            {
                distance = pt.distance(projection);
                part.x = projection.x;
                part.y = projection.y;
                nearest = Some(wire);
            }
        }
    }
    nearest
}

pub(super) fn hit_wire(paths: &[(Wire, Vec<Pos2>)], pt: Pos2) -> Option<Wire> {
    let mut near = 5.5;
    let mut best = None;
    for (wire, path) in paths.iter().rev() {
        for edge in path.windows(2) {
            let d = Rect::from_two_pos(edge[0], edge[1]).distance_to_pos(pt);
            if d < near {
                near = d;
                best = Some(*wire);
            }
        }
    }
    best
}
