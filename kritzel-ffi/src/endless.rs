#[derive(uniffi::Record)]
pub struct CanvasLimit {
    pub left: f64,
    pub top: f64,
}

#[derive(uniffi::Record)]
pub struct CanvasOffset {
    pub x: f64,
    pub y: f64,
}

#[uniffi::export]
pub fn clamp_endless_camera(limit: CanvasLimit, zoom: f64, offset: CanvasOffset) -> CanvasOffset {
    let edge = kritzel_core::endless::CanvasEdge {
        left: limit.left,
        top: limit.top,
    };
    let (x, y) = edge.clamp_offset(zoom, offset.x, offset.y);
    CanvasOffset { x, y }
}
#[derive(uniffi::Enum)]
pub enum CanvasNavigation {
    Free,
    OneNote,
}

impl From<kritzel_core::endless::CanvasMode> for CanvasNavigation {
    fn from(mode: kritzel_core::endless::CanvasMode) -> Self {
        match mode {
            kritzel_core::endless::CanvasMode::Free => Self::Free,
            kritzel_core::endless::CanvasMode::OneNote => Self::OneNote,
        }
    }
}

impl From<CanvasNavigation> for kritzel_core::endless::CanvasMode {
    fn from(mode: CanvasNavigation) -> Self {
        match mode {
            CanvasNavigation::Free => Self::Free,
            CanvasNavigation::OneNote => Self::OneNote,
        }
    }
}
