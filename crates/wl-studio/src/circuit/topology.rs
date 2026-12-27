//! The analytical circuits consist of unbranched two-terminal paths. Following
//! each path in both rails' actual wiring assigns passive elements to a side.
use super::{Graph, Kind, Part, Pin, Result};
use std::collections::{HashMap, HashSet};

#[derive(Default, Clone, Copy)]
pub(super) struct Series {
    pub(super) l_uh: f64,
    pub(super) r_mohm: f64,
    pub(super) inv_c_uf: f64,
}
pub(super) enum Circuit {
    Dab { primary: Series, secondary: Series },
    Step { volts: f64, series: Series },
}

impl Graph {
    /// Structural validation for project loading. Unconnected, incomplete or
    /// electrically invalid drawings remain editable until check() is invoked.
    pub fn validate(&self) -> Result<()> {
        if self.parts.len() > 64 || self.wires.len() > 128 {
            return Err("电路最多支持 64 个元件和 128 条连线".into());
        }
        if ![
            self.phase_deg,
            self.duration_us,
            self.pwm.frequency_khz,
            self.pwm.duty_pct,
            self.pwm.dead_ns,
            self.pwm.jitter_ns,
            self.pwm.coss_pf,
            self.pwm.bus_nh,
            self.pwm.bus_mohm,
        ]
        .iter()
        .all(|v| v.is_finite())
        {
            return Err("移相角、仿真时长和 PWM 参数必须为有限数值".into());
        }
        let mut parts = HashMap::new();
        let mut labels = HashSet::new();
        for p in &self.parts {
            if p.id == 0 || parts.insert(p.id, p.kind).is_some() || !labels.insert(p.label()) {
                return Err(format!(
                    "{} 的元件编号为零、重复或与已有标号冲突",
                    p.label()
                ));
            }
            if !(-10000.0..=10000.0).contains(&p.x)
                || !(-10000.0..=10000.0).contains(&p.y)
                || !p.value.is_finite()
                || !p.phase_deg.is_finite()
                || p.rotation > 3
            {
                return Err(format!("{} 坐标超出画布范围或参数无效", p.label()));
            }
        }
        for wire in &self.wires {
            for pin in [wire.a, wire.b] {
                let kind = parts
                    .get(&pin.part)
                    .ok_or_else(|| format!("连线指向不存在的元件，编号 {}", pin.part))?;
                if pin.port >= kind.pins() {
                    return Err(format!(
                        "编号 {} 的{}没有端口 {}",
                        pin.part,
                        kind.name(),
                        pin.port
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn check(&self) -> Result<()> {
        if self.is_mna() {
            self.network().map(|_| ())
        } else {
            self.circuit().map(|_| ())
        }
    }

    fn unique(&self, kind: Kind) -> Result<&Part> {
        let mut parts = self.parts.iter().filter(|p| p.kind == kind);
        let item = parts
            .next()
            .ok_or_else(|| format!("缺少{}，请添加后连线", kind.name()))?;
        if let Some(other) = parts.next() {
            return Err(format!(
                "{} 和 {} 重复，当前模式只支持一个{}",
                item.label(),
                other.label(),
                kind.name()
            ));
        }
        Ok(item)
    }

    pub(super) fn circuit(&self) -> Result<Circuit> {
        use Kind::*;
        self.validate()?;
        if self.pwm.jitter_ns != 0. {
            return Err("周期抖动仅适用于 MNA 开关电路".into());
        }
        if self.pwm.coss_pf != 0. || self.pwm.bus_nh != 0. || self.pwm.bus_mohm != 0. {
            return Err("开关与母排寄生参数仅用于 MNA 瞬态，请启用开关网络或将寄生参数置零".into());
        }
        let source = self.unique(Source)?;
        let mut net = Net::build(self)?;
        let result = if self.is_dab() {
            let p = self.unique(Primary)?;
            let t = self.unique(Transformer)?;
            let s = self.unique(Secondary)?;
            let output = self.unique(Sink)?;
            if self.manual_phase && !(-90.0..=90.).contains(&self.phase_deg) {
                return Err("单移相角必须在 −90° 至 90° 之间".into());
            }
            let (mut primary, mut secondary) = (Series::default(), Series::default());
            for port in 0..2 {
                net.direct(source.pin(port), p.pin(port))?;
                net.direct(s.pin(port + 2), output.pin(port))?;
                net.follow(p.pin(port + 2), t.pin(port), false, &mut primary)?;
                net.follow(t.pin(port + 2), s.pin(port), false, &mut secondary)?;
            }
            Circuit::Dab { primary, secondary }
        } else {
            range(source, 1e-3, 1e6, "V")?;
            if !(1e-3..=1e9).contains(&self.duration_us) {
                return Err("阶跃仿真时长应在 0.001 至 1e9 µs 之间".into());
            }
            let mut series = Series::default();
            net.follow(source.pin(0), source.pin(1), true, &mut series)?;
            if series.l_uh < 1e-6 || series.inv_c_uf <= 0. {
                return Err("串联 RLC 回路需要正电容且总电感至少为 1e−6 µH".into());
            }
            Circuit::Step {
                volts: source.value,
                series,
            }
        };
        for p in &self.parts {
            if matches!(p.kind, Inductor | Resistor | Capacitor) && !net.used.contains(&p.id) {
                return Err(format!("{} 位于孤立支路，未接入主回路", p.label()));
            }
        }
        Ok(result)
    }
}

pub(super) fn range(p: &Part, min: f64, max: f64, units: &str) -> Result<()> {
    if (min..=max).contains(&p.value) {
        Ok(())
    } else {
        Err(format!(
            "{} 的取值应在 {min} 至 {max} {units} 之间",
            p.label()
        ))
    }
}

struct Net<'a> {
    parts: HashMap<u32, &'a Part>,
    peer: HashMap<Pin, Pin>,
    used: HashSet<u32>,
}
impl<'a> Net<'a> {
    fn build(g: &'a Graph) -> Result<Self> {
        let mut net = Self {
            parts: g.parts.iter().map(|p| (p.id, p)).collect(),
            peer: HashMap::new(),
            used: HashSet::new(),
        };
        for wire in &g.wires {
            if wire.a.part == wire.b.part {
                return Err(format!("{} 自连短路，请断开导线", net.name(wire.a)));
            }
            for (a, b) in [(wire.a, wire.b), (wire.b, wire.a)] {
                if net.peer.insert(a, b).is_some() {
                    return Err(format!(
                        "{} 有重复接线或分叉，每个端口只能连接一条导线",
                        net.name(a)
                    ));
                }
            }
        }
        for p in &g.parts {
            let mut pins = (0..p.kind.pins()).map(|i| p.pin(i));
            if pins.clone().all(|a| !net.peer.contains_key(&a)) {
                return Err(format!("孤立元件 {} 尚未接线", p.label()));
            }
            if let Some(a) = pins.find(|a| !net.peer.contains_key(a)) {
                return Err(format!("{} 开路，请补全连线", net.name(a)));
            }
        }
        Ok(net)
    }
    fn name(&self, pin: Pin) -> String {
        let p = self.parts[&pin.part];
        let terminal = if p.kind.pins() == 4 {
            ["左上 +", "左下 −", "右上 +", "右下 −"][pin.port as usize]
        } else if matches!(p.kind, Kind::Source | Kind::Sink) {
            ["正极", "负极"][pin.port as usize]
        } else {
            ["左端", "右端"][pin.port as usize]
        };
        format!("{} {}", p.label(), terminal)
    }
    fn direct(&self, from: Pin, to: Pin) -> Result<()> {
        if self.peer[&from] != to {
            return Err(format!(
                "直流侧接线错误，{} 应直接连接 {}，串联元件请置于交流侧",
                self.name(from),
                self.name(to)
            ));
        }
        Ok(())
    }
    fn follow(&mut self, from: Pin, to: Pin, rlc: bool, series: &mut Series) -> Result<()> {
        let mut pin = from;
        loop {
            let at = self.peer[&pin];
            if at == to {
                return Ok(());
            }
            let p = self.parts[&at.part];
            match p.kind {
                Kind::Inductor => {
                    range(p, 0., 1e9, "µH")?;
                    series.l_uh += p.value;
                }
                Kind::Resistor => {
                    range(p, 0., 1e9, "mΩ")?;
                    series.r_mohm += p.value;
                }
                Kind::Capacitor if rlc => {
                    range(p, 1e-3, 1e9, "µF")?;
                    series.inv_c_uf += 1. / p.value;
                }
                Kind::Capacitor => {
                    return Err(format!(
                        "DAB 暂不支持串联电容 {}，请移除或改用 RLC 模式",
                        p.label()
                    ))
                }
                _ => {
                    return Err(format!(
                        "{} 接到 {}，应通往 {}，请检查极性或短路",
                        self.name(from),
                        self.name(at),
                        self.name(to)
                    ))
                }
            }
            if !self.used.insert(p.id) {
                return Err(format!("{} 被回路重复经过，请检查短路或分支", p.label()));
            }
            pin = p.pin(1 - at.port);
        }
    }
}
