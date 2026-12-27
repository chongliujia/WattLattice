//! Switch-level examples are ordinary editable graphs. Junctions with two
//! wires act as movable elbows. Neither the solver nor probes depend on XY.
use super::{Gate, Graph, Kind, Part, Pin, Wire};
use std::sync::LazyLock;
use Kind::*;

impl Graph {
    pub fn title(&self) -> &'static str {
        if self.parts.is_empty() {
            "空白原理图"
        } else if self.is_mna() {
            // Keep example titles through layout and parameter changes, but
            // never apply a saved template name to a different topology.
            static EXAMPLES: LazyLock<[(Graph, &str); 4]> = LazyLock::new(|| {
                [
                    (Graph::buck(), "降压变换  /  Buck"),
                    (Graph::boost(), "升压变换  /  Boost"),
                    (Graph::inverter(), "全桥逆变  /  IGBT"),
                    (Graph::llc(), "半桥谐振  /  LLC"),
                ]
            });
            let devices = |p: &Part| (p.id, p.kind);
            EXAMPLES
                .iter()
                .find(|(example, _)| {
                    self.wires == example.wires
                        && self
                            .parts
                            .iter()
                            .map(devices)
                            .eq(example.parts.iter().map(devices))
                })
                .map_or("开关网络  /  MNA", |(_, name)| *name)
        } else if self.is_dab() {
            "双有源桥  /  DAB"
        } else {
            "串联电路  /  RLC"
        }
    }

    fn switched(frequency_khz: f64, duty_pct: f64, dead_ns: f64, periods: f64) -> Self {
        let mut g = Self::empty();
        g.pwm.enabled = true;
        g.pwm.frequency_khz = frequency_khz;
        g.pwm.duty_pct = duty_pct;
        g.pwm.dead_ns = dead_ns;
        g.duration_us = periods * 1000. / frequency_khz;
        g
    }

    fn device(&mut self, kind: Kind, x: f32, y: f32, rotation: u8, value: f64) -> u32 {
        let id = self.next_id(kind);
        let mut part = Part::new(id, kind, x, y);
        part.rotation = rotation;
        part.value = value;
        self.parts.push(part);
        id
    }

    fn link(&mut self, (a, i): (u32, u8), (b, j): (u32, u8)) {
        self.wires.push(Wire {
            a: Pin { part: a, port: i },
            b: Pin { part: b, port: j },
        });
    }

    fn junction(&mut self, x: f32, y: f32, pins: &[(u32, u8)]) -> u32 {
        let id = self.device(Junction, x, y, 0, 0.);
        for &pin in pins {
            self.link((id, 0), pin);
        }
        id
    }

    fn probes(&mut self, current: u32, voltage1: u32, voltage2: u32) {
        self.pwm.current = current;
        self.pwm.voltage1 = voltage1;
        self.pwm.voltage2 = voltage2;
    }

    fn complementary(&mut self, ids: &[u32]) {
        for part in &mut self.parts {
            if ids.contains(&part.id) {
                part.gate = Gate::Low;
            }
        }
    }

    pub fn buck() -> Self {
        let mut g = Self::switched(100., 50., 0., 40.);
        let v = g.device(Source, 65., 200., 0, 48.);
        let q = g.device(Mosfet, 210., 80., 0, 12.);
        let d = g.device(Diode, 340., 200., 3, 0.7);
        let l = g.device(Inductor, 460., 80., 0, 47.);
        g.link((v, 0), (q, 0));
        g.junction(340., 80., &[(q, 1), (d, 1), (l, 0)]);
        let ground = g.junction(340., 320., &[(v, 1), (d, 0)]);
        let c = g.filter(l, ground, 4_000.);
        g.probes(l, v, c);
        g
    }

    pub fn boost() -> Self {
        let mut g = Self::switched(100., 40., 0., 60.);
        let v = g.device(Source, 65., 200., 0, 24.);
        let l = g.device(Inductor, 210., 80., 0, 47.);
        let q = g.device(Mosfet, 340., 200., 1, 12.);
        let d = g.device(Diode, 460., 80., 0, 0.7);
        g.link((v, 0), (l, 0));
        g.junction(340., 80., &[(l, 1), (q, 0), (d, 0)]);
        let ground = g.junction(340., 320., &[(v, 1), (q, 1)]);
        let c = g.filter(d, ground, 8_000.);
        g.probes(l, v, c);
        g
    }

    fn filter(&mut self, feed: u32, ground: u32, load_mohm: f64) -> u32 {
        let c = self.device(Capacitor, 580., 200., 1, 10.);
        let r = self.device(Resistor, 740., 200., 1, load_mohm);
        self.junction(580., 80., &[(feed, 1), (c, 0), (r, 0)]);
        self.junction(580., 320., &[(ground, 0), (c, 1), (r, 1)]);
        c
    }

    pub fn inverter() -> Self {
        let mut g = Self::switched(20., 50., 500., 6.);
        let v = g.device(Source, 65., 200., 0, 400.);
        let a = g.device(Igbt, 260., 110., 1, 20.);
        let b = g.device(Igbt, 260., 290., 1, 20.);
        let c = g.device(Igbt, 760., 110., 1, 20.);
        let d = g.device(Igbt, 760., 290., 1, 20.);
        g.complementary(&[b, c]);
        let l = g.device(Inductor, 435., 200., 0, 120.);
        let r = g.device(Resistor, 585., 200., 0, 8_000.);
        g.junction(260., 35., &[(v, 0), (a, 0), (c, 0)]);
        g.junction(260., 365., &[(v, 1), (b, 1), (d, 1)]);
        g.junction(260., 200., &[(a, 1), (b, 0), (l, 0)]);
        g.junction(760., 200., &[(c, 1), (d, 0), (r, 1)]);
        g.link((l, 1), (r, 0));
        g.probes(l, l, r);
        g
    }

    pub fn llc() -> Self {
        let mut g = Self::switched(100., 50., 100., 20.);
        let v = g.device(Source, 65., 210., 0, 400.);
        let q1 = g.device(Mosfet, 200., 75., 1, 30.);
        let q2 = g.device(Mosfet, 200., 255., 1, 30.);
        g.complementary(&[q2]);
        let lr = g.device(Inductor, 330., 156., 0, 15.);
        let cr = g.device(Capacitor, 450., 156., 0, 0.11);
        let lm = g.device(Inductor, 540., 330., 1, 160.);
        let t = g.device(Transformer, 700., 210., 0, 0.);
        g.junction(200., 0., &[(v, 0), (q1, 0)]);
        g.junction(200., 156., &[(q1, 1), (q2, 0), (lr, 0)]);
        g.link((lr, 1), (cr, 0));
        g.junction(540., 156., &[(cr, 1), (lm, 0), (t, 0)]);
        let neg = g.junction(200., 420., &[(v, 1), (q2, 1)]);
        let bottom = g.junction(540., 420., &[(neg, 0), (lm, 1)]);
        let corner = g.junction(625., 420., &[(bottom, 0)]);
        g.junction(625., 264., &[(corner, 0), (t, 1)]);

        // Four upward-pointing diodes. The AC inputs are the two leg midpoints.
        let a = g.device(Diode, 840., 72., 3, 0.7);
        let b = g.device(Diode, 840., 348., 3, 0.7);
        let c = g.device(Diode, 975., 72., 3, 0.7);
        let d = g.device(Diode, 975., 348., 3, 0.7);
        g.junction(840., 156., &[(a, 0), (b, 1), (t, 2)]);
        g.junction(975., 264., &[(c, 0), (d, 1), (t, 3)]);
        let cap = g.device(Capacitor, 1110., 210., 1, 2.2);
        let load = g.device(Resistor, 1245., 210., 1, 20_000.);
        let top = g.junction(975., 0., &[(a, 1), (c, 1)]);
        let bottom = g.junction(975., 420., &[(b, 0), (d, 0)]);
        g.junction(1110., 0., &[(top, 0), (cap, 0), (load, 0)]);
        g.junction(1110., 420., &[(bottom, 0), (cap, 1), (load, 1)]);
        g.probes(lr, t, cap);
        g
    }
}
