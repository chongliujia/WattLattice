use super::*;

#[test]
fn connections_route_around_symbols_and_labels() {
    let mut obstructed = Graph::rlc();
    // Put the capacitor between the supply and resistor, forcing a detour.
    obstructed.parts[1].x = 820.;
    for g in [
        Graph::default(),
        Graph::rlc(),
        Graph::buck(),
        Graph::boost(),
        Graph::inverter(),
        Graph::llc(),
        obstructed,
    ] {
        for part in &g.parts {
            assert!(free(&g, part), "Overlapping part {part:?}");
        }
        for w in &g.wires {
            let obstacles = obstacles(&g, *w);
            let path = route(&g, *w, &obstacles).unwrap();
            let tip = |pin: Pin| terminal(get_part(&g, pin).unwrap(), pin.port);
            assert_eq!(path[0], tip(w.a));
            assert_eq!(*path.last().unwrap(), tip(w.b));
            for edge in path.windows(2) {
                assert!(edge[0].x == edge[1].x || edge[0].y == edge[1].y);
            }
            let start = usize::from(!branch(&g, w.a));
            let end = path.len() - usize::from(!branch(&g, w.b));
            for edge in path[start..end].windows(2) {
                assert!(clear(edge[0], edge[1], &obstacles), "{w:?} {path:?}");
            }
        }
    }
}

#[test]
fn disallow_duplicate_connections_and_remove_incident_wires() {
    let mut g = Graph::rlc();
    let mut c = Canvas::default();
    let w = g.wires.remove(0);
    c.pin_click(&mut g, w.a);
    let occupied = g.wires[0].a;
    c.pin_click(&mut g, occupied);
    assert!(c.busy());
    assert_eq!(g.wires.len(), 3);
    c.pin_click(&mut g, w.b);
    assert!(!c.busy());
    assert_eq!(g.wires.len(), 4);
    c.selected = Some(w.b.part);
    assert!(c.delete(&mut g));
    assert_eq!((g.parts.len(), g.wires.len()), (3, 2));
    assert!(g
        .wires
        .iter()
        .all(|w| get_part(&g, w.a).is_some() && get_part(&g, w.b).is_some()));
}

#[test]
fn drag_wires_and_components_commit_on_release() {
    let (ctx, mut c, mut g) = (Context::default(), Canvas::default(), Graph::rlc());
    let r = default_bounds();
    let frame = |c: &mut Canvas, g: &mut Graph, pos: Pos2, pressed: Option<bool>| {
        let mut events = vec![Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            });
        }
        let input = RawInput {
            screen_rect: Some(r),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                c.show(ui, r, g, &Design::default());
            });
        });
    };
    let a = terminal(&g.parts[0], 0);
    let b = terminal(&g.parts[1], 0);
    let mid = a.lerp(b, 0.5);
    for press in [None, Some(true), Some(false)] {
        frame(&mut c, &mut g, mid, press);
    }
    assert!(c.delete(&mut g));
    assert_eq!((g.parts.len(), g.wires.len()), (4, 3));
    frame(&mut c, &mut g, a, Some(true));
    frame(&mut c, &mut g, b, None);
    assert_eq!(g.wires.len(), 3);
    frame(&mut c, &mut g, b, Some(false));
    assert_eq!(g.wires.len(), 4);
    let start = centre(&g.parts[1]);
    let dest = pos2(350., 240.);
    frame(&mut c, &mut g, start, Some(true));
    frame(&mut c, &mut g, dest, None);
    assert_eq!(centre(&g.parts[1]), start);
    frame(&mut c, &mut g, dest, Some(false));
    assert_eq!(centre(&g.parts[1]), dest);
    assert_eq!(g.wires.len(), 4);
}

#[test]
fn insert_junction_and_fan_out_without_shorting_ports() {
    let mut g = Graph::rlc();
    let mut c = Canvas::default();
    let mut j = Part::new(g.next_id(Kind::Junction), Kind::Junction, 251., 120.);
    let split = on_wire(&g, &mut j, c.view(default_bounds()));
    assert_eq!(split, Some(g.wires[0]));
    assert_eq!(j.y, 116.);
    let node = Pin {
        part: j.id,
        port: 0,
    };
    c.add(&mut g, j, split);
    assert_eq!(g.wires.len(), 5);
    assert!(occupied(&g, node) && !locked(&g, node));
    let id = g.next_id(Kind::Resistor);
    g.parts.push(Part::new(id, Kind::Resistor, 420., 260.));
    c.pin_click(&mut g, node);
    c.pin_click(&mut g, Pin { part: id, port: 0 });
    assert_eq!(g.wires.len(), 6);
    c.connect(&mut g, node, Pin { part: id, port: 0 });
    assert_eq!(g.wires.len(), 6);
    c.pin_click(&mut g, node);
    assert!(c.delete(&mut g));
    assert_eq!(g.wires.len(), 3);
}

#[test]
fn turn_component_without_changing_connectivity_or_probe_assignments() {
    let mut g = Graph::buck();
    let index = g.parts.iter().position(|p| p.kind == Kind::Mosfet).unwrap();
    let mut c = Canvas {
        selected: Some(g.parts[index].id),
        ..Default::default()
    };
    let start = g.clone();
    for n in 1..=4 {
        assert!(c.rotate(&mut g));
        let switch = &g.parts[index];
        assert_eq!(
            terminal(switch, 0),
            centre(switch) + rotated(vec2(-46., 0.), n)
        );
        assert_eq!(g.wires, start.wires);
        assert_eq!(g.pwm, start.pwm);
    }
    assert_eq!(g, start);
    c.selected = Some(g.pwm.current);
    assert!(c.delete(&mut g));
    assert_eq!(g.pwm.current, 0);
    assert_ne!(g.pwm.voltage1, 0);
}

#[test]
fn converter_branches_do_not_hide_under_other_leads() {
    for g in [
        Graph::buck(),
        Graph::boost(),
        Graph::inverter(),
        Graph::llc(),
    ] {
        let view = Canvas::default().view(default_bounds());
        let paths = routes(&g, view);
        for (i, (w, line)) in paths.iter().enumerate() {
            for (other, rest) in &paths[..i] {
                for a in line.windows(2) {
                    for b in rest.windows(2) {
                        let ab = Rect::from_two_pos(a[0], a[1]);
                        let cd = Rect::from_two_pos(b[0], b[1]);
                        if ab.intersects(cd) {
                            let overlap = ab.intersect(cd).size();
                            assert!(
                                overlap.length() < 0.001,
                                "overlapping leads {w:?} {other:?} {a:?} {b:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
