#![cfg_attr(feature = "pdf", doc = include_str!("../README.md"))]
#![cfg_attr(
    not(feature = "pdf"),
    doc = "Standalone reMarkable `.rm` stroke rasterizer. Enable the default `pdf` feature for PDF inspection and planner compositing."
)]

mod brush;
#[cfg(feature = "pdf")]
mod document;
#[cfg(feature = "pdf")]
mod native;
mod overlay;
#[cfg(feature = "pdf")]
mod planner;
#[cfg(feature = "pdf")]
mod render;
mod standalone;

pub const DEFAULT_DPI: i32 = 200;

pub use rmscene;

#[cfg(feature = "pdf")]
pub use document::{Document, DocumentSource, PageLink, Rect};
#[cfg(feature = "pdf")]
pub use planner::{PlannerIndex, PlannerKind, index_planner_dates};
#[cfg(feature = "pdf")]
pub use render::render_planner_page;
pub use standalone::{
    Background, CanvasSize, CropRegion, DeviceProfile, GridOverlay, LayerFilter, MarginOverlay,
    Orientation, RenderOptions, SceneSource, render_rm_to_png, render_scene_to_png,
};

/// Errors retain their category and their underlying I/O, scene, or image error.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[cfg(feature = "pdf")]
    #[error("PDFium initialization failed: {0}")]
    Initialization(String),
    #[cfg(feature = "pdf")]
    #[error("PDFium library digest does not match the pinned release")]
    LibraryDigest,
    #[cfg(feature = "pdf")]
    #[error("PDFium {operation} failed (code {code})")]
    Pdfium {
        operation: &'static str,
        code: std::ffi::c_ulong,
    },
    #[cfg(feature = "pdf")]
    #[error("page index {page} out of bounds (document has {pages} pages)")]
    PageOutOfBounds { page: isize, pages: usize },
    #[cfg(feature = "pdf")]
    #[error("year must be positive")]
    InvalidYear,
    #[error("page pixel dimensions are invalid or exceed bitmap limits")]
    Dimensions,
    #[error("invalid render option: {0}")]
    InvalidOption(String),
    #[error("failed to render rm strokes: {0}")]
    Strokes(#[from] rmscene::Error),
    #[cfg(feature = "pdf")]
    #[error("failed to parse stroke SVG: {0}")]
    Svg(#[from] resvg::usvg::Error),
    #[error("failed to encode PNG: {0}")]
    Image(#[from] image::ImageError),
}

pub type Result<T> = std::result::Result<T, Error>;
