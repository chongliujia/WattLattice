//! Parametric solids in millimetres. X follows window height, Y is stack
//! depth, Z points from the return leg towards the wound leg.
//! The core is the extrusion of the actual P1 mesh, excluding air cells.
use crate::core_fem::Input;
use crate::winding::{Conductor, Side, Winding};
use std::{collections::BTreeMap, fmt::Write};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub offset: f64,
    pub thickness: f64,
    pub turns: u32,
}
impl Layer {
    pub fn end(self) -> f64 {
        self.offset + self.thickness
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stack {
    pub height: f64,
    pub edge: f64,
    pub gap: f64,
    pub turns: [u32; 2],
    pub thickness: [f64; 2],
    pub winding: Winding,
}
impl Stack {
    /// Split series turns evenly. Earlier layers of each side receive any
    /// remainder, so all turns are integral and each side keeps its total build.
    pub fn layers(self) -> Result<Vec<(Side, Layer)>, String> {
        let counts = self.winding.counts(self.turns[0], self.turns[1])?;
        let mut index = [0u32; 2];
        let mut offset = self.edge;
        let mut out = Vec::with_capacity(self.winding.count);
        for &side in self.winding.sides() {
            let j = usize::from(side == Side::Secondary);
            let turns = self.turns[j] / counts[j] + u32::from(index[j] < self.turns[j] % counts[j]);
            let thickness = self.thickness[j] * (f64::from(turns) / f64::from(self.turns[j]));
            let layer = Layer {
                offset,
                thickness,
                turns,
            };
            out.push((side, layer));
            offset = layer.end() + self.gap;
            index[j] += 1;
        }
        Ok(out)
    }
    pub fn max_gap(self, width: f64) -> f64 {
        ((width - self.edge - self.thickness[0] - self.thickness[1])
            / self.winding.count.saturating_sub(1).max(1) as f64)
            .max(0.)
    }
    pub fn end(self) -> f64 {
        self.edge
            + self.thickness[0]
            + self.thickness[1]
            + self.gap * self.winding.count.saturating_sub(1) as f64
    }
    pub fn start(self, window_height: f64) -> f64 {
        (window_height - self.height) * 0.5
    }
    /// Signed transverse clearance at the ends of the winding pack.
    /// The rectangular short-circuit model alone cannot detect a fillet clash.
    pub fn clearance(self, core: &Input) -> Option<f64> {
        if core.geometry.toroid {
            return None;
        }
        let ([width, height], r) = core.dimensions();
        let dy = (r - self.start(height)).max(0.);
        let inset = r - (r * r - dy * dy).max(0.).sqrt();
        Some(self.edge.min(width - self.end()) - inset)
    }
}

/// This preview uses exactly the same material breaks and rounding as FEM.
pub fn window_grid(bytes: &[u8]) -> Result<(Vec<f64>, Vec<f64>), String> {
    let study: wl_project::Study = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    study.validate().map_err(|e| e.to_string())?;
    let wl_project::Study::Window(t) = study else {
        return Err("expected a window".into());
    };
    let shape = t.sections(0.).map_err(|e| e.to_string())?;
    let (x, y) =
        wl_solver::fem::grid(&shape.slices[0].2, t.mesh_mm * 1e-3).map_err(|e| e.to_string())?;
    let mm = |coords: Vec<f64>| coords.into_iter().map(|x| x * 1000.).collect();
    Ok((mm(x), mm(y)))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Core,
    Primary,
    Secondary,
    Spacing,
}
impl Part {
    pub fn name(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Primary => "primary",
            Self::Secondary => "secondary",
            Self::Spacing => "interlayer_space",
        }
    }
}

#[derive(Debug)]
pub struct Face {
    pub ids: [usize; 3],
    /// Input 2D cell, only on the exposed front of the magnetic core.
    pub cell: Option<usize>,
}
#[derive(Debug)]
pub struct Solid {
    pub part: Part,
    pub points: Vec<[f64; 3]>,
    pub faces: Vec<Face>,
    pub turns: u32,
    pub conductor: Option<Conductor>,
}

/// Extrude a positively oriented planar triangulation. Opposite interior edges
/// cancel. All remaining edges, including the gap walls, become side faces.
fn extrude(
    part: Part,
    points: &[[f64; 2]],
    cells: impl Iterator<Item = (usize, [usize; 3])>,
    ends: [f64; 2],
) -> Solid {
    let n = points.len();
    let mut body = Solid {
        part,
        points: Vec::with_capacity(2 * n),
        faces: vec![],
        turns: 0,
        conductor: None,
    };
    for end in ends {
        for &[u, v] in points {
            body.points.push(if part == Part::Core {
                [v, end, u]
            } else {
                [end, u, v]
            });
        }
    }
    let mut boundary = BTreeMap::new();
    for (idx, [a, b, c]) in cells {
        body.faces.push(Face {
            ids: [a, c, b],
            cell: (part == Part::Core).then_some(idx),
        });
        body.faces.push(Face {
            ids: [a + n, b + n, c + n],
            cell: None,
        });
        for (u, v) in [(a, b), (b, c), (c, a)] {
            if boundary.remove(&(v, u)).is_none() {
                boundary.insert((u, v), ());
            }
        }
    }
    for (a, b) in boundary.into_keys() {
        for ids in [[a, b, b + n], [a, b + n, a + n]] {
            body.faces.push(Face { ids, cell: None });
        }
    }
    body
}

// Rounded offsets of the rectangular limb. Both the complete pack and the
// half section contain vertices on Y=0, so the cut agrees with the 2D layers.
fn pack(core: &Input, height: f64, layer: Layer, part: Part, cut: bool) -> Solid {
    let y = core.depth_mm() * 0.5;
    let z = core.window_mm[0] * 0.5;
    let top = z + core.geometry.wall_mm;
    let mut points = Vec::new();
    let mut path = |r: f64| {
        let mut half = vec![[0., z - r]];
        for j in 0..=16 {
            let (s, c) = (std::f64::consts::FRAC_PI_2 * (j as f64 / 16. - 1.)).sin_cos();
            half.push([y + r * c, z + r * s]);
        }
        for j in 0..=16 {
            let (s, c) = (std::f64::consts::FRAC_PI_2 * j as f64 / 16.).sin_cos();
            half.push([y + r * c, top + r * s]);
        }
        half.push([0., top + r]);
        if !cut {
            for i in (1..half.len() - 1).rev() {
                let [x, z] = half[i];
                half.push([-x, z]);
            }
        }
        let mut ids = Vec::new();
        for pt in half {
            if Some(&pt) != points.last() {
                points.push(pt);
            }
            ids.push(points.len() - 1);
        }
        if !cut {
            ids.push(ids[0]);
        }
        ids
    };
    let inner = path(layer.offset);
    let outer = path(layer.end());
    let mut cells = vec![];
    for j in 1..inner.len() {
        let (a, b, c, d) = (inner[j - 1], outer[j - 1], outer[j], inner[j]);
        cells.push([a, b, c]);
        if a != d {
            cells.push([a, c, d]);
        }
    }
    extrude(
        part,
        &points,
        cells.into_iter().enumerate(),
        [-height * 0.5, height * 0.5],
    )
}

pub struct Assembly {
    pub solids: Vec<Solid>,
    pub cells: usize,
    pub clearance: Option<f64>,
    pub cut: bool,
}
impl Assembly {
    pub fn build(core: &Input, stack: Stack, cut: bool) -> Result<Self, String> {
        let mesh = core.mesh()?;
        let half = core.depth_mm() * 0.5;
        if !half.is_finite() || half <= 0. {
            return Err("有效截面积必须为正值".into());
        }
        let mut points = vec![];
        let mut remap = vec![None; mesh.points.len()];
        let cells = mesh
            .cells
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.air)
            .map(|(index, cell)| {
                let tri = cell.ids.map(|idx| {
                    *remap[idx].get_or_insert_with(|| {
                        points.push(mesh.points[idx].map(|x| x * 1000.));
                        points.len() - 1
                    })
                });
                (index, tri)
            })
            .collect::<Vec<_>>();
        let mut solids = vec![extrude(
            Part::Core,
            &points,
            cells.into_iter(),
            [if cut { 0. } else { -half }, half],
        )];
        if !core.geometry.toroid {
            if [stack.thickness[0], stack.thickness[1], stack.height]
                .iter()
                .any(|t| !t.is_finite() || *t <= 0.)
                || !stack.gap.is_finite()
                || !stack.edge.is_finite()
                || stack.gap < 0.
                || stack.edge < 0.
                || stack.height > core.window_mm[1]
                || stack.end() > core.window_mm[0] * (1. + 1e-12)
            {
                return Err("绕组超出磁芯窗口".into());
            }
            for (i, (side, layer)) in stack.layers()?.into_iter().enumerate() {
                let part = match side {
                    Side::Primary => Part::Primary,
                    Side::Secondary => Part::Secondary,
                };
                let mut body = pack(core, stack.height, layer, part, cut);
                body.turns = layer.turns;
                body.conductor = Some(stack.winding.conductor(side));
                solids.push(body);
                if i + 1 < stack.winding.count && stack.gap > 0. {
                    let spacer = Layer {
                        offset: layer.end(),
                        thickness: stack.gap,
                        turns: 0,
                    };
                    solids.push(pack(core, stack.height, spacer, Part::Spacing, cut));
                }
            }
        }
        Ok(Self {
            solids,
            cells: mesh.cells.len(),
            clearance: stack.clearance(core),
            cut,
        })
    }

    /// Wavefront OBJ groups are dimensioned envelopes in millimetres.
    pub fn obj(&self) -> Result<String, String> {
        if self.cut || self.clearance.is_some_and(|c| c < -1e-9) {
            return Err("只能导出完整且无圆角干涉的装配".into());
        }
        let mut data = String::from("# WattLattice CAD | units: mm | winding envelopes | interlayer_space indicates clearance only\n");
        let mut start = 1;
        let mut seen = [0usize; 4];
        for body in &self.solids {
            let count = &mut seen[body.part as usize];
            *count += 1;
            let name = body.part.name();
            if *count == 1 {
                writeln!(&mut data, "o {name}").unwrap();
            } else {
                writeln!(&mut data, "o {name}_{count}").unwrap();
            }
            if let Some(conductor) = body.conductor {
                writeln!(&mut data, "# turns {} conductor {conductor:?}", body.turns).unwrap();
            }
            for [x, y, z] in &body.points {
                writeln!(&mut data, "v {x} {y} {z}").unwrap();
            }
            for f in &body.faces {
                let [a, b, c] = f.ids.map(|i| start + i);
                writeln!(&mut data, "f {a} {b} {c}").unwrap();
            }
            start += body.points.len();
        }
        Ok(data)
    }
}
