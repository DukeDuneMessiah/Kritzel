use super::{err, KritzelError};
use std::sync::Arc;
#[uniffi::export]
pub fn block_operation(input: String) -> Result<String, KritzelError> {
    kritzel_core::block_commands::block_operation(&input).map_err(err)
}
#[uniffi::export]
pub fn category_operation(input: String, command: String) -> Result<String, KritzelError> {
    kritzel_core::block_commands::category_operation(&input, &command).map_err(err)
}
#[uniffi::export]
pub fn category_name(name: String) -> String {
    kritzel_core::block_categories::cat_name(&name)
}
#[uniffi::export]
pub fn category_key(name: String) -> String {
    kritzel_core::block_categories::cat_key(&name)
}
#[uniffi::export]
pub fn category_pick_first(a: String, b: String) -> Result<bool, KritzelError> {
    let a = serde_json::from_str(&a).map_err(err)?;
    let b = serde_json::from_str(&b).map_err(err)?;
    Ok(std::ptr::eq(
        kritzel_core::block_categories::Entry::better(&a, &b),
        &a,
    ))
}
#[uniffi::export]
pub fn shape_anchors(kind: String, points: Vec<f64>) -> Option<Vec<f64>> {
    kritzel_core::snap::anchors(&kind, &points)
}
#[uniffi::export]
pub fn shape_lock(kind: String, points: Vec<f64>, moving: u32) -> Result<Vec<f64>, KritzelError> {
    kritzel_core::snap::lock(&kind, &points, moving as usize).map_err(err)
}
/// What a shape snapped to: snap point (ring) and guide lines (vertical at x, horizontal at y). Display only.
#[derive(uniffi::Record)]
pub struct SnapHint {
    pub point_x: Option<f64>,
    pub point_y: Option<f64>,
    pub guide_x: Option<f64>,
    pub guide_y: Option<f64>,
}
impl From<kritzel_core::snap::SnapHint> for SnapHint {
    fn from(hint: kritzel_core::snap::SnapHint) -> Self {
        Self {
            point_x: hint.point.map(|p| p.0),
            point_y: hint.point.map(|p| p.1),
            guide_x: hint.guide_x,
            guide_y: hint.guide_y,
        }
    }
}
/// Result of `SnapScene::refine_hint`: snapped control points and the matching hint.
#[derive(uniffi::Record)]
pub struct SnapRefined {
    pub points: Vec<f64>,
    pub hint: SnapHint,
}
/// Snapped corner when dragging out a shape via its frame (triangle, ellipse, rhombus, star).
#[derive(uniffi::Record)]
pub struct SnapDragBox {
    pub end_x: f64,
    pub end_y: f64,
    pub hint: SnapHint,
}
/// Snapped shape when dragging a frame grip (element JSON as in the page).
#[derive(uniffi::Record)]
pub struct SnapFrameGrip {
    pub shape_json: String,
    pub hint: SnapHint,
}
fn shape_of(json: &str) -> Result<kritzel_core::model::Shape, KritzelError> {
    match serde_json::from_str(json).map_err(err)? {
        kritzel_core::model::Element::Shape(shape) => Ok(shape),
        _ => Err(err("Element ist keine Form.")),
    }
}
/// Frame grips of a shape as x/y pairs, in the order that `SnapScene::frame_grip` means by `grip_index`
/// (corners top left, top right, bottom right, bottom left, then side midpoints top, right, bottom, left; lines: ends).
#[uniffi::export]
pub fn shape_grip_points(shape_json: String) -> Result<Vec<f64>, KritzelError> {
    let shape = shape_of(&shape_json)?;
    Ok(kritzel_core::object_touch::shape_grips(&shape)
        .into_iter()
        .flat_map(|grip| grip.point)
        .collect())
}
#[derive(uniffi::Object)]
pub struct SnapScene {
    inner: kritzel_core::snap::Scene,
}
#[uniffi::export]
impl SnapScene {
    #[uniffi::constructor]
    pub fn from_page_json(page: String) -> Result<Arc<Self>, KritzelError> {
        let page: kritzel_core::Page = serde_json::from_str(&page).map_err(err)?;
        Ok(Arc::new(Self {
            inner: kritzel_core::snap::Scene::new(&page.elements),
        }))
    }
    #[allow(clippy::too_many_arguments)]
    pub fn refine(
        &self,
        kind: String,
        points: Vec<f64>,
        radius: f64,
        self_id: Option<String>,
        moving: u32,
        shift: bool,
    ) -> Result<Vec<f64>, KritzelError> {
        self.inner
            .refine(
                &kind,
                &points,
                radius,
                self_id.as_deref(),
                moving as usize,
                shift,
            )
            .map_err(err)
    }
    /// Like `refine`, plus snap point and guide lines for display.
    #[allow(clippy::too_many_arguments)]
    pub fn refine_hint(
        &self,
        kind: String,
        points: Vec<f64>,
        radius: f64,
        self_id: Option<String>,
        moving: u32,
        shift: bool,
    ) -> Result<SnapRefined, KritzelError> {
        let (points, hint) = self
            .inner
            .refine_hint(
                &kind,
                &points,
                radius,
                self_id.as_deref(),
                moving as usize,
                shift,
            )
            .map_err(err)?;
        Ok(SnapRefined {
            points,
            hint: hint.into(),
        })
    }
    /// Dragging out via the frame (triangle, ellipse, rhombus, star): snap the dragged corner; `None` if nothing snaps.
    pub fn drag_box(
        &self,
        start_x: f64,
        start_y: f64,
        end_x: f64,
        end_y: f64,
        radius: f64,
    ) -> Option<SnapDragBox> {
        self.inner
            .refine_drag_box((start_x, start_y), (end_x, end_y), radius)
            .map(|((end_x, end_y), hint)| SnapDragBox {
                end_x,
                end_y,
                hint: hint.into(),
            })
    }
    /// Drag frame grip `grip_index` (see `shape_grip_points`) of a shape by `(dx, dy)` and let it snap;
    /// `None` if nothing snaps or the shape does not fit (lines, rotated ellipses, quadrilaterals).
    pub fn frame_grip(
        &self,
        shape_json: String,
        grip_index: u32,
        dx: f64,
        dy: f64,
        radius: f64,
        min_size: f64,
    ) -> Result<Option<SnapFrameGrip>, KritzelError> {
        let shape = shape_of(&shape_json)?;
        let grips = kritzel_core::object_touch::shape_grips(&shape);
        let grip = *grips
            .get(grip_index as usize)
            .ok_or_else(|| err("Ungültiger Griff."))?;
        let Some((snapped, hint)) =
            self.inner
                .refine_frame_grip(&shape, grip, [dx, dy], radius, min_size)
        else {
            return Ok(None);
        };
        let json =
            serde_json::to_string(&kritzel_core::model::Element::Shape(snapped)).map_err(err)?;
        Ok(Some(SnapFrameGrip {
            shape_json: json,
            hint: hint.into(),
        }))
    }
    pub fn group(&self, page: String, radius: f64) -> Result<Vec<f64>, KritzelError> {
        let page: kritzel_core::Page = serde_json::from_str(&page).map_err(err)?;
        Ok(self
            .inner
            .snap_group(&page.elements, radius)
            .map(|(x, y)| vec![x, y])
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(id: &str, p: [f64; 4]) -> String {
        serde_json::json!({"t":"f","id":id,"k":"RECT","pen":"BALLPOINT","c":0,"w":2.0,"p":p})
            .to_string()
    }

    fn scene() -> Arc<SnapScene> {
        let page = serde_json::json!({
            "id": "p", "w": 600, "h": 800, "tpl": "BLANK",
            "elements": [serde_json::from_str::<serde_json::Value>(&rect("o", [300., 100., 400., 160.])).unwrap()]
        });
        SnapScene::from_page_json(page.to_string()).unwrap()
    }

    #[test]
    fn hints_and_frame_grips_cross_the_boundary() {
        let scene = scene();
        let refined = scene
            .refine_hint(
                "RECT".into(),
                vec![20., 20., 297., 90.],
                16.,
                None,
                1,
                false,
            )
            .unwrap();
        assert_eq!(refined.points, vec![20., 20., 300., 90.]);
        assert_eq!(refined.hint.guide_x, Some(300.));
        assert_eq!(refined.hint.point_x, None);
        let drag = scene
            .drag_box(20., 20., 297., 90., 16.)
            .expect("rastet ein");
        assert_eq!((drag.end_x, drag.end_y), (300., 90.));
        assert!(scene.drag_box(20., 20., 60., 70., 16.).is_none());
        // Rectangle, right side grip (index 5) moved 97 to the right.
        let shape = rect("r", [20., 20., 200., 70.]);
        let grips = shape_grip_points(shape.clone()).unwrap();
        assert_eq!(grips.len(), 16);
        assert_eq!((grips[10], grips[11]), (200., 45.));
        let grip = scene
            .frame_grip(shape.clone(), 5, 97., 0., 16., 8.)
            .unwrap()
            .expect("rastet ein");
        assert_eq!(grip.hint.guide_x, Some(300.));
        let snapped: serde_json::Value = serde_json::from_str(&grip.shape_json).unwrap();
        let p: Vec<f64> = snapped["p"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        assert_eq!(p, vec![20., 20., 300., 70.]);
        assert!(scene
            .frame_grip(shape.clone(), 5, 40., 0., 16., 8.)
            .unwrap()
            .is_none());
        assert!(scene.frame_grip(shape, 99, 0., 0., 16., 8.).is_err());
    }
}
