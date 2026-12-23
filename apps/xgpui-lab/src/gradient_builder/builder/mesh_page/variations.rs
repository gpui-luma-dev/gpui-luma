//! Palette thumbnails recolor the current grid. Saved variations also restore its geometry.
use super::*;
use crate::gradient_builder::ImageAdjustments;

#[derive(Clone, PartialEq)]
pub(super) struct MeshSnapshot {
    grid: MeshGridPreset,
    points: Vec<ControlPoint>,
    background: ColorValue,
    adjustments: ImageAdjustments,
    grain: f32,
    palette: usize,
    phase: f32,
}

impl MeshSnapshot {
    fn thumbnail(&self) -> Option<Arc<RenderImage>> {
        let points =
            self.points.iter().map(|p| p.with_color(self.adjustments.adjust_color(p.color))).collect::<Vec<_>>();
        rasterize_mesh_gradient_preview(
            size(px(90.), px(54.)),
            &encode_points(&points, OutputSpace::Srgb),
            encode(self.adjustments.adjust_color(self.background), OutputSpace::Srgb),
            false,
        )
    }
}

pub(super) struct Variation {
    snapshot: MeshSnapshot,
    button: Entity<Button>,
}

impl Variation {
    pub(super) fn presets(look: &Look, cx: &mut Context<GradientBuilder>) -> Vec<Self> {
        MESH_PALETTE_NAMES
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let grid = MeshGridPreset::SampleThreeByFour;
                let mut points = default_mesh_points(grid);
                mesh::apply_mesh_palette(&mut points, i);
                let snapshot = MeshSnapshot {
                    grid,
                    points,
                    background: default_mesh_background(),
                    adjustments: ImageAdjustments::default(),
                    grain: 0.,
                    palette: i,
                    phase: 0.,
                };
                Self::new(i, label, snapshot, look, cx)
            })
            .collect()
    }

    fn new(i: usize, label: &str, snapshot: MeshSnapshot, look: &Look, cx: &mut Context<GradientBuilder>) -> Self {
        let button =
            workshop::thumbnail(("mesh", i), label, snapshot.thumbnail(), look, cx, GradientBuilder::recall_mesh);
        Self { snapshot, button }
    }
}

impl GradientBuilder {
    pub(super) fn mesh_snapshot(&self) -> MeshSnapshot {
        MeshSnapshot {
            grid: self.mesh_grid_preset,
            points: self.points.clone(),
            background: self.background,
            adjustments: self.image_adjustments,
            grain: self.mesh_page.grain,
            palette: self.mesh_palette,
            phase: self.mesh_palette_phase,
        }
    }

    pub(super) fn set_mesh_adjustments(&mut self, adjustments: ImageAdjustments, grain: f32, cx: &mut Context<Self>) {
        self.image_adjustments = adjustments;
        self.mesh_page.grain = grain;
        for (track, value) in [
            (&self.saturation_slider, adjustments.saturation),
            (&self.vibrance_slider, adjustments.vibrance),
            (&self.mesh_page.grain_slider, grain),
        ] {
            track.update(cx, |s, cx| s.set_value(value, cx));
        }
    }

    pub(super) fn load_mesh(&mut self, mesh: MeshSnapshot, cx: &mut Context<Self>) {
        if self.mesh_palette_animation {
            self.toggle_mesh_animation(cx);
        }
        self.dismiss_mesh_editor(cx);
        if self.mesh_grid_preset != mesh.grid {
            self.mesh_grid_preset = mesh.grid;
            let (rows, cols) = mesh.grid.dimensions();
            self.mesh_grid_selector.update(cx, |s, cx| {
                s.set_selected_id(format!("{rows}x{cols}"), cx);
            });
            self.point_ids = (self.next_point_id..self.next_point_id + mesh.points.len() as u64).collect();
            self.next_point_id += mesh.points.len() as u64;
        }
        self.points = mesh.points;
        self.mesh_palette = mesh.palette;
        self.mesh_palette_phase = mesh.phase;
        self.background = mesh.background;
        self.sync_mesh_background_stop(cx);
        self.set_mesh_adjustments(mesh.adjustments, mesh.grain, cx);
        self.export_status = None;
        self.ensure_preview_image_cache(self.preview_size, cx);
        cx.notify();
    }

    pub(super) fn recall_mesh(&mut self, i: usize, cx: &mut Context<Self>) {
        let current = self.mesh_snapshot();
        let next = if i < MESH_PALETTE_NAMES.len() {
            let mut next = current.clone();
            next.palette = i;
            next.phase = 0.;
            mesh::apply_mesh_palette(&mut next.points, i);
            next
        } else {
            self.mesh_page.variations[i].snapshot.clone()
        };
        if next != current || self.mesh_palette_animation {
            self.mesh_page.previous = Some(current);
            self.load_mesh(next, cx);
        }
    }

    pub(super) fn save_mesh(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.mesh_snapshot();
        let variations = &mut self.mesh_page.variations;
        if variations.iter().any(|v| v.snapshot == snapshot) {
            return;
        }
        let i = variations.len();
        variations.push(Variation::new(i, &format!("Variation {}", i + 1), snapshot, &self.look, cx));
        cx.notify();
    }

    pub(super) fn mesh_variations(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.mesh_page;
        let current = self.mesh_snapshot();
        let active = page.variations.iter().position(|v| v.snapshot == current);
        workshop::variation_strip(
            &self.look,
            active,
            page.variations.iter().map(|v| &v.button),
            &page.save,
            page.previous.as_ref().map(|_| &page.undo),
            cx,
        )
    }
}
