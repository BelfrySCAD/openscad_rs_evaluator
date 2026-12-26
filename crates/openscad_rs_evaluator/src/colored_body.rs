//! A piece of geometry with its colour and its part in the scene.

use crate::geom::*;
use crate::value::Value;
use std::sync::Arc;

pub type Rgba = [f32; 4];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum BodyRole {
    #[default]
    Normal,
    /// `#`
    Highlight,
    /// `%`
    Background,
    /// `!`
    ShowOnly,
    /// The part of a `#` operand that the operation removed, shown as a ghost.
    HighlightGhost,
}

/// What a body with no color() is drawn with where no theme says otherwise.
pub const DEFAULT_GEOMETRY_COLOR: Rgba = [0.9, 0.85, 0.1, 1.0];
pub const CUT_FACE_COLOR: Rgba = [157.0 / 255.0, 203.0 / 255.0, 81.0 / 255.0, 1.0];
/// In `tri_colors`: a triangle that takes the theme's body colour, or its cut-face colour.
pub const THEME_BODY_COLOR: Rgba = [-1.0, -1.0, -1.0, 1.0];
pub const THEME_CUT_COLOR: Rgba = [-2.0, -2.0, -2.0, 1.0];

#[derive(Clone)]
pub struct ColoredBody {
    pub body: Option<Solid>,
    /// `None`: no color() was given, so it follows the theme.
    pub color: Option<Rgba>,
    pub section: Option<Section>,
    /// `body` is only `section` made one unit thick, to be drawn.
    pub flat_preview: bool,
    /// What a picked triangle of a 2D shape is known by.
    pub section_id: Option<u32>,
    /// Where a 2D shape that was moved out of its plane is shown. An operation on it flattens it.
    pub section_xform: Mat3x4,
    pub role: BodyRole,
    pub export_name: Option<String>,
    pub export_owners: Vec<String>,
    /// One per triangle of `body`, where they are not all one colour.
    pub tri_colors: Option<Vec<Rgba>>,
    /// The parts a union was made of, kept for a difference that must colour each by itself.
    pub merged_from: Option<Arc<Vec<ColoredBody>>>,
    /// What is known without building the mesh.
    pub known_empty: Option<bool>,
    pub known_status: Option<MeshError>,
    /// A mesh that is no closed solid: it can be shown and exported, not operated on.
    pub raw_mesh: Option<Arc<MeshGL>>,
}
impl Default for ColoredBody {
    fn default() -> Self {
        ColoredBody {
            body: None,
            color: None,
            section: None,
            flat_preview: false,
            section_id: None,
            section_xform: NO_TURN,
            role: BodyRole::Normal,
            export_name: None,
            export_owners: vec![],
            tri_colors: None,
            merged_from: None,
            known_empty: None,
            known_status: None,
            raw_mesh: None,
        }
    }
}

impl ColoredBody {
    pub fn solid(body: Solid) -> Self {
        ColoredBody { body: Some(body), ..Default::default() }
    }
    pub fn flat(section: Section) -> Self {
        ColoredBody { section: Some(section), ..Default::default() }
    }
    pub fn is_display_only(&self) -> bool {
        self.raw_mesh.is_some()
    }
    /// Drawn see-through and in no operation or export.
    pub fn is_modifier_ghost(&self) -> bool {
        matches!(self.role, BodyRole::Background | BodyRole::HighlightGhost)
    }
    pub fn body_is_empty(&mut self) -> bool {
        *self.known_empty.get_or_insert_with(|| self.body.as_ref().is_none_or(|b| b.is_empty()))
    }
    pub fn body_status(&mut self) -> MeshError {
        *self.known_status.get_or_insert_with(|| self.body.as_ref().map_or(MeshError::NoError, |b| b.status()))
    }
}

/// Whether a union is empty, as far as its operands already know.
pub fn union_empty_of<'a>(ops: impl IntoIterator<Item = &'a ColoredBody>) -> Option<bool> {
    let mut all_empty = Some(true);
    for b in ops {
        match b.known_empty {
            Some(false) => return Some(false),
            None => all_empty = None,
            Some(true) => {}
        }
    }
    all_empty
}

pub fn color_to_value(color: &Option<[f64; 4]>) -> Value {
    color.map_or(Value::Undef, Value::nums)
}
pub fn value_to_color(v: &Value) -> Option<Rgba> {
    let l = v.as_list().filter(|l| l.len() == 4)?;
    let mut c = [0.0; 4];
    for (c, v) in c.iter_mut().zip(l.iter()) {
        *c = v.as_num()? as f32;
    }
    Some(c)
}

pub const TOP_LEVEL_2D_HEIGHT: f64 = 1.0;

/// The bodies with every 2D shape made `flat_height` thick, so all of them can be drawn.
pub fn to_renderable_bodies(bodies: &[ColoredBody], flat_height: f64) -> Vec<ColoredBody> {
    let flat = |cb: &ColoredBody| {
        let (None, Some(section)) = (&cb.body, &cb.section) else { return cb.clone() };
        let mut body = extrude(section, flat_height);
        if let Some(id) = cb.section_id.filter(|_| !body.is_empty()) {
            let mut mesh = body.get_mesh_gl64(-1);
            mesh.run_original_id = vec![id];
            mesh.run_index = vec![0, mesh.tri_verts.len() as u64];
            mesh.run_transform.clear();
            mesh.face_id.clear();
            body = Solid::from_mesh64(&mesh);
        }
        ColoredBody {
            body: Some(body.transform(&cb.section_xform)),
            color: cb.color,
            flat_preview: true,
            section: cb.section.clone(),
            section_xform: cb.section_xform,
            role: cb.role,
            export_name: cb.export_name.clone(),
            export_owners: cb.export_owners.clone(),
            ..Default::default()
        }
    };
    bodies.iter().map(flat).collect()
}

/// A 3D transform as seen from above.
pub fn project_to_2d(m: &Mat3x4) -> Mat2x3 {
    let flat = |v: Vec3| Vec2::new(v.x, v.y);
    Mat2x3::from_cols(flat(m.x), flat(m.y), flat(m.w))
}
/// False when nothing is left: the transform turns the shape on edge, or scales it to nothing.
pub fn transform_section(cs: &mut Section, m: &Mat3x4) -> bool {
    let p = project_to_2d(m);
    if p.x.x * p.y.y - p.y.x * p.x.y == 0.0 {
        *cs = Section::default();
        return false;
    }
    *cs = cs.transform(&p);
    true
}
/// Puts a 2D shape that was only shown elsewhere there for good.
pub fn project_section_xform(b: &mut ColoredBody) -> bool {
    let Some(cs) = b.section.as_mut().filter(|_| b.section_xform != NO_TURN) else { return true };
    let kept = transform_section(cs, &b.section_xform);
    b.section_xform = NO_TURN;
    kept
}
pub const ZERO_SCALE_2D_WARNING: &str = "Scaling a 2D object with 0 - removing object";
