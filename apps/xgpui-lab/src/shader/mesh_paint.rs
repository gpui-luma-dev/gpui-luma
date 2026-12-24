//! Editable paint-lab fixture shared with the mesh coverage benchmark.
use super::{Parameter, mesh_tangent::MeshTangent};
use std::sync::Arc;
use xgpui_shader::{ControlPoint, MeshGradient, MeshGrid};

pub(super) fn fixture() -> anyhow::Result<MeshGradient> {
    let grid = MeshGrid::regular(
        3,
        3,
        vec![
            [1., 0.15, 0.12],
            [1., 0.65, 0.1],
            [0.3, 0.3, 1.],
            [0.95, 0.2, 0.6],
            [0.5, 0.8, 0.8],
            [0.1, 0.6, 1.],
            [0.45, 0.1, 0.8],
            [0.1, 0.9, 0.6],
            [0.1, 0.3, 0.8],
        ],
    )?;
    MeshGradient::new(grid, 18)
}

/// All three coverage shapes retain the same immutable source until a point changes.
pub(super) struct MeshPaint {
    pub source: Arc<MeshGradient>,
    tangents: Vec<[MeshTangent; 2]>,
    motion: Option<([f32; 2], f32)>,
}

fn tangents(p: &ControlPoint) -> [MeshTangent; 2] {
    [p.u_tangent, p.v_tangent].map(MeshTangent::from_vector)
}

impl MeshPaint {
    pub fn new() -> Self {
        let source = Arc::new(fixture().expect("valid 3×3 benchmark mesh"));
        let tangents = source.grid().points().iter().map(tangents).collect();
        Self { source, tangents, motion: None }
    }

    pub fn value(&self, index: usize, parameter: Parameter) -> f32 {
        let p = self.source.grid().points()[index];
        let [u, v] = self.tangents[index];
        match parameter {
            Parameter::X => p.position[0],
            Parameter::Y => p.position[1],
            Parameter::MeshRed => p.color[0],
            Parameter::MeshGreen => p.color[1],
            Parameter::MeshBlue => p.color[2],
            Parameter::UAngle => u.angle,
            Parameter::ULength => u.length,
            Parameter::VAngle => v.angle,
            Parameter::VLength => v.length,
            _ => unreachable!("not a mesh parameter"),
        }
    }

    fn replace(&mut self, index: usize, point: ControlPoint) {
        let current = self.source.grid().points();
        if current[index] == point {
            return;
        }
        let mut points = current.to_vec();
        points[index] = point;
        let grid = MeshGrid::new(3, 3, points).expect("bounded mesh controls");
        self.source = Arc::new(self.source.with_grid(grid).expect("unchanged mesh dimensions and subdivisions"));
    }

    pub fn edit(&mut self, index: usize, parameter: Parameter, value: f32) {
        let mut p = self.source.grid().points()[index];
        let [u, v] = &mut self.tangents[index];
        match parameter {
            Parameter::X => p.position[0] = value,
            Parameter::Y => p.position[1] = value,
            Parameter::MeshRed => p.color[0] = value,
            Parameter::MeshGreen => p.color[1] = value,
            Parameter::MeshBlue => p.color[2] = value,
            Parameter::UAngle => u.angle = value,
            Parameter::ULength => u.length = value,
            Parameter::VAngle => v.angle = value,
            Parameter::VLength => v.length = value,
            _ => unreachable!("not a mesh parameter"),
        }
        p.u_tangent = u.vector();
        p.v_tangent = v.vector();
        self.replace(index, p);
    }

    pub fn reset_tangents(&mut self, index: usize) {
        let mut p = self.source.grid().points()[index];
        p.u_tangent = [0.5, 0.];
        p.v_tangent = [0., 0.5];
        self.tangents[index] = tangents(&p);
        self.replace(index, p);
    }

    pub fn advance(&mut self, dt: f32) {
        let mut center = self.source.grid().points()[4];
        let (origin, elapsed) = self.motion.get_or_insert((center.position, 0.));
        *elapsed += dt;
        center.position = [
            (origin[0] + 0.22 * elapsed.sin()).clamp(0., 1.),
            (origin[1] + 0.2 * (*elapsed * 0.7).sin()).clamp(0., 1.),
        ];
        self.replace(4, center);
    }

    pub fn freeze(&mut self) {
        // The current snapshot already holds the visible pose. Restart from it after editing.
        self.motion = None;
    }
}
