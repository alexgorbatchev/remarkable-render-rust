use crate::{
    Error, Result,
    brush::{
        Viewport, composite_pixmap_over, is_eraser, is_translucent_underlay, pen_kind,
        render_line_item,
    },
    overlay::{draw_grid, draw_margins},
};
use image::{ImageEncoder, codecs::png::PngEncoder};
use resvg::tiny_skia::{Color, Pixmap};
use rmscene::{BlockData, CrdtId, Group, Line, LineItem, Scene};
use std::collections::{BTreeMap, BTreeSet};

/// Target reMarkable tablet hardware profile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DeviceProfile {
    /// reMarkable 1 / 2 (`1404 x 1872` at `226` DPI, grayscale).
    #[default]
    Remarkable2,
    /// reMarkable Paper Pro (`1620 x 2160` at `229` DPI, color).
    PaperPro,
    /// reMarkable Paper Pro Move (`954 x 1696` at `264` DPI, color).
    PaperProMove,
}

impl DeviceProfile {
    /// Returns whether this tablet hardware supports color ink and shaders.
    pub const fn supports_color(self) -> bool {
        match self {
            Self::Remarkable2 => false,
            Self::PaperPro | Self::PaperProMove => true,
        }
    }

    /// Returns native `.rm` canvas dimensions for the requested orientation.
    pub const fn canvas(self, orientation: Orientation) -> CanvasSize {
        let (width, height, native_dpi) = match self {
            Self::Remarkable2 => (1404.0, 1872.0, 226.0),
            Self::PaperPro => (1620.0, 2160.0, 229.0),
            Self::PaperProMove => (954.0, 1696.0, 264.0),
        };
        match orientation {
            Orientation::Portrait => CanvasSize {
                width,
                height,
                native_dpi,
            },
            Orientation::Landscape => CanvasSize {
                width: height,
                height: width,
                native_dpi,
            },
        }
    }
}

/// Page orientation for preset device canvases.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Orientation {
    #[default]
    Portrait,
    Landscape,
}

/// Canvas geometry in native `.rm` screen units and hardware DPI.
///
/// In reMarkable v6 `.rm` coordinates, `x = 0` is the horizontal center of the page
/// (`x` spans `[-width / 2.0, width / 2.0]`) and `y = 0` is the top edge
/// (`y` spans `[0.0, height]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasSize {
    pub width: f64,
    pub height: f64,
    pub native_dpi: f64,
}

impl CanvasSize {
    pub const fn new(width: f64, height: f64, native_dpi: f64) -> Self {
        Self {
            width,
            height,
            native_dpi,
        }
    }

    pub fn min_x(self) -> f64 {
        -self.width / 2.0
    }

    pub fn max_x(self) -> f64 {
        self.width / 2.0
    }

    pub fn min_y(self) -> f64 {
        0.0
    }

    pub fn max_y(self) -> f64 {
        self.height
    }
}

impl Default for CanvasSize {
    fn default() -> Self {
        DeviceProfile::Remarkable2.canvas(Orientation::Portrait)
    }
}

/// Canvas background fill for standalone `.rm` rendering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Background {
    /// Warm e-ink paper surface (`#f7f5f0`, opaque).
    #[default]
    Paper,
    /// Pure opaque white (`#ffffff`).
    White,
    /// Fully transparent (`rgba(0, 0, 0, 0)`).
    Transparent,
    /// Custom straight RGBA color.
    Rgba([u8; 4]),
}

impl Background {
    /// Returns straight RGBA8 bytes `[r, g, b, a]` for this background.
    pub const fn rgba(self) -> [u8; 4] {
        match self {
            Self::Paper => [247, 245, 240, 255],
            Self::White => [255, 255, 255, 255],
            Self::Transparent => [0, 0, 0, 0],
            Self::Rgba(rgba) => rgba,
        }
    }
}

/// Coordinate grid inspection overlay in native `.rm` units (center-origin X, top-origin Y).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridOverlay {
    /// Spacing between grid lines in native `.rm` units (default: `100.0`).
    pub spacing: f64,
    /// Emphasize every Nth line as a major grid line with tick labels (default: `2`).
    pub major_every: u32,
    /// Draw numeric coordinate tick labels along the top and left edges (default: `true`).
    pub show_labels: bool,
    /// Emphasize the vertical `x = 0` center axis (default: `true`).
    pub show_origin_axis: bool,
}

impl Default for GridOverlay {
    fn default() -> Self {
        Self {
            spacing: 100.0,
            major_every: 2,
            show_labels: true,
            show_origin_axis: true,
        }
    }
}

/// Page safe-margin guide overlay in native `.rm` units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarginOverlay {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl MarginOverlay {
    /// Create uniform margin guides on all four sides.
    pub const fn uniform(margin: f64) -> Self {
        Self {
            top: margin,
            right: margin,
            bottom: margin,
            left: margin,
        }
    }
}

impl Default for MarginOverlay {
    fn default() -> Self {
        Self::uniform(72.0)
    }
}

/// Layer selection rule for standalone `.rm` rendering.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LayerFilter {
    /// Render all visible layers (respecting layer and ancestor `visible` flags).
    #[default]
    Visible,
    /// Render every layer regardless of visibility flags.
    All,
    /// Render only layers whose label (or ancestor label) matches one of the given names,
    /// even if that layer is marked hidden on the tablet.
    Names(Vec<String>),
}

/// Sub-region of the canvas to render.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CropRegion {
    /// Native `.rm` coordinate rectangle: `x` in center-origin space (`[-width/2, width/2]`),
    /// `y` in top-origin space (`[0, height]`), with positive `width` and `height`.
    Coordinates {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    /// Normalized page rectangle in `[0.0, 1.0]` relative to page left (`0.0 = -width/2`)
    /// and page top (`0.0 = 0.0`), with positive `width` and `height`.
    Normalized {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
}

/// Options controlling standalone `.rm`-to-PNG rasterization.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderOptions {
    /// Canvas geometry in native `.rm` units (default: Remarkable2 Portrait).
    pub canvas: CanvasSize,
    /// Optional target output DPI; `None` uses `canvas.native_dpi`.
    pub dpi: Option<f64>,
    /// Optional explicit output pixel dimensions `(width, height)`, overriding `dpi` and `zoom`.
    pub output_size: Option<(u32, u32)>,
    /// Zoom scale multiplier applied when deriving pixel size from DPI (default: `1.0`).
    pub zoom: f64,
    /// Canvas background fill (default: `Background::Paper`).
    pub background: Background,
    /// Optional coordinate grid overlay.
    pub grid: Option<GridOverlay>,
    /// Optional page margin guide overlay.
    pub margins: Option<MarginOverlay>,
    /// Layer visibility or isolation filter (default: `LayerFilter::Visible`).
    pub layers: LayerFilter,
    /// Optional coordinate-space or normalized sub-region crop.
    pub crop: Option<CropRegion>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            canvas: CanvasSize::default(),
            dpi: None,
            output_size: None,
            zoom: 1.0,
            background: Background::default(),
            grid: None,
            margins: None,
            layers: LayerFilter::default(),
            crop: None,
        }
    }
}

impl RenderOptions {
    /// Create render options sized for a device preset and orientation.
    pub fn for_device(profile: DeviceProfile, orientation: Orientation) -> Self {
        Self {
            canvas: profile.canvas(orientation),
            ..Self::default()
        }
    }

    pub fn with_device(mut self, profile: DeviceProfile, orientation: Orientation) -> Self {
        self.canvas = profile.canvas(orientation);
        self
    }

    pub fn with_canvas(mut self, canvas: CanvasSize) -> Self {
        self.canvas = canvas;
        self
    }

    pub fn with_dpi(mut self, dpi: f64) -> Self {
        self.dpi = Some(dpi);
        self
    }

    pub fn with_output_size(mut self, width: u32, height: u32) -> Self {
        self.output_size = Some((width, height));
        self
    }

    pub fn with_zoom(mut self, zoom: f64) -> Self {
        self.zoom = zoom;
        self
    }

    pub fn with_background(mut self, background: Background) -> Self {
        self.background = background;
        self
    }

    pub fn with_grid(mut self, grid: GridOverlay) -> Self {
        self.grid = Some(grid);
        self
    }

    pub fn with_margins(mut self, margins: MarginOverlay) -> Self {
        self.margins = Some(margins);
        self
    }

    pub fn with_layer_filter(mut self, filter: LayerFilter) -> Self {
        self.layers = filter;
        self
    }

    pub fn with_layer(mut self, name: impl Into<String>) -> Self {
        self.layers = LayerFilter::Names(vec![name.into()]);
        self
    }

    pub fn with_layers<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.layers = LayerFilter::Names(names.into_iter().map(Into::into).collect());
        self
    }

    pub fn with_crop(mut self, crop: CropRegion) -> Self {
        self.crop = Some(crop);
        self
    }
}

/// Input for standalone `.rm` rendering: raw v6 `.rm` bytes or a parsed [`rmscene::Scene`].
pub enum SceneSource<'a> {
    Bytes(&'a [u8]),
    Scene(&'a Scene),
}

impl<'a> From<&'a [u8]> for SceneSource<'a> {
    fn from(value: &'a [u8]) -> Self {
        Self::Bytes(value)
    }
}

impl<'a> From<&'a Vec<u8>> for SceneSource<'a> {
    fn from(value: &'a Vec<u8>) -> Self {
        Self::Bytes(value)
    }
}

impl<'a> From<&'a Scene> for SceneSource<'a> {
    fn from(value: &'a Scene) -> Self {
        Self::Scene(value)
    }
}

/// Rasterize raw v6 `.rm` bytes or a parsed [`rmscene::Scene`] directly to an RGBA PNG without a PDF background.
///
/// ```
/// use remarkable_render::{Background, DeviceProfile, Orientation, RenderOptions, render_rm_to_png};
///
/// let options = RenderOptions::for_device(DeviceProfile::PaperPro, Orientation::Portrait)
///     .with_dpi(72.0)
///     .with_background(Background::Paper);
/// let png = render_rm_to_png(&[][..], &options)?;
/// assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
/// # Ok::<(), remarkable_render::Error>(())
/// ```
pub fn render_rm_to_png<'a>(
    source: impl Into<SceneSource<'a>>,
    options: &RenderOptions,
) -> Result<Vec<u8>> {
    match source.into() {
        SceneSource::Scene(scene) => render_scene_to_png(scene, options),
        SceneSource::Bytes(bytes) => {
            if bytes.is_empty() {
                let empty = Scene::default();
                render_scene_to_png(&empty, options)
            } else {
                let scene = rmscene::parse(bytes)?;
                render_scene_to_png(&scene, options)
            }
        }
    }
}

/// Rasterize a parsed [`rmscene::Scene`] directly to an RGBA PNG without a PDF background.
pub fn render_scene_to_png(scene: &Scene, options: &RenderOptions) -> Result<Vec<u8>> {
    let viewport = resolve_viewport(options)?;
    validate_overlays(options)?;

    let mut canvas_pixmap =
        Pixmap::new(viewport.width_px, viewport.height_px).ok_or(Error::Dimensions)?;
    let [br, bg, bb, ba] = options.background.rgba();
    canvas_pixmap.fill(Color::from_rgba8(br, bg, bb, ba));

    let mut ink = Pixmap::new(viewport.width_px, viewport.height_px).ok_or(Error::Dimensions)?;

    let layers = collect_filtered_layers(scene, &options.layers);
    for layer_items in layers {
        // Render translucent underlays (highlighters & shaders) beneath opaque pen ink in each layer.
        for (item, line) in &layer_items {
            if is_translucent_underlay(pen_kind(line)) {
                render_line_item(&mut ink, viewport, item, line);
            }
        }
        // Render pen strokes and erasers in CRDT stroke order.
        for (item, line) in &layer_items {
            let kind = pen_kind(line);
            if !is_translucent_underlay(kind) && !is_eraser(kind) {
                render_line_item(&mut ink, viewport, item, line);
            }
        }
        for (item, line) in &layer_items {
            if is_eraser(pen_kind(line)) {
                render_line_item(&mut ink, viewport, item, line);
            }
        }
    }

    composite_pixmap_over(&mut canvas_pixmap, &ink);

    if let Some(grid) = options.grid {
        draw_grid(&mut canvas_pixmap, viewport, grid);
    }
    if let Some(margins) = options.margins {
        draw_margins(&mut canvas_pixmap, viewport, options.canvas, margins);
    }

    encode_pixmap_png(&canvas_pixmap)
}

fn resolve_viewport(options: &RenderOptions) -> Result<Viewport> {
    let canvas = options.canvas;
    if !canvas.width.is_finite()
        || !canvas.height.is_finite()
        || !canvas.native_dpi.is_finite()
        || canvas.width <= 0.0
        || canvas.height <= 0.0
        || canvas.native_dpi <= 0.0
    {
        return Err(Error::Dimensions);
    }

    if !options.zoom.is_finite() || options.zoom <= 0.0 {
        return Err(Error::InvalidOption(
            "zoom must be finite and positive".into(),
        ));
    }

    let (origin_x, origin_y, view_w, view_h) = match options.crop {
        None => (canvas.min_x(), canvas.min_y(), canvas.width, canvas.height),
        Some(CropRegion::Coordinates {
            x,
            y,
            width,
            height,
        }) => {
            if !x.is_finite()
                || !y.is_finite()
                || !width.is_finite()
                || !height.is_finite()
                || width <= 0.0
                || height <= 0.0
            {
                return Err(Error::InvalidOption(
                    "coordinate crop must have finite origin and positive width/height".into(),
                ));
            }
            (x, y, width, height)
        }
        Some(CropRegion::Normalized {
            x,
            y,
            width,
            height,
        }) => {
            const EPS: f64 = 1e-9;
            if !x.is_finite()
                || !y.is_finite()
                || !width.is_finite()
                || !height.is_finite()
                || x < 0.0
                || y < 0.0
                || width <= 0.0
                || height <= 0.0
                || x + width > 1.0 + EPS
                || y + height > 1.0 + EPS
            {
                return Err(Error::InvalidOption(
                    "normalized crop must lie within [0.0, 1.0] with positive width/height".into(),
                ));
            }
            (
                canvas.min_x() + x * canvas.width,
                canvas.min_y() + y * canvas.height,
                width * canvas.width,
                height * canvas.height,
            )
        }
    };

    let (width_px, height_px, scale_x, scale_y) = if let Some((w, h)) = options.output_size {
        validate_pixel_dimensions(f64::from(w), f64::from(h))?;
        (w, h, f64::from(w) / view_w, f64::from(h) / view_h)
    } else {
        let target_dpi = options.dpi.unwrap_or(canvas.native_dpi);
        if !target_dpi.is_finite() || target_dpi <= 0.0 {
            return Err(Error::Dimensions);
        }
        let scale = (target_dpi / canvas.native_dpi) * options.zoom;
        let w = (view_w * scale).ceil();
        let h = (view_h * scale).ceil();
        let (wi, hi) = validate_pixel_dimensions(w, h)?;
        (wi, hi, f64::from(wi) / view_w, f64::from(hi) / view_h)
    };

    Ok(Viewport {
        origin_x,
        origin_y,
        scale_x,
        scale_y,
        stroke_scale: (scale_x * scale_y).sqrt(),
        width_px,
        height_px,
    })
}

fn validate_pixel_dimensions(width: f64, height: f64) -> Result<(u32, u32)> {
    if !width.is_finite()
        || !height.is_finite()
        || width < 1.0
        || height < 1.0
        || width > f64::from(i32::MAX / 4)
        || height > f64::from(i32::MAX)
        || width * height * 4.0 > f64::from(u32::MAX)
    {
        return Err(Error::Dimensions);
    }
    Ok((width as u32, height as u32))
}

fn validate_overlays(options: &RenderOptions) -> Result<()> {
    if let Some(grid) = options.grid
        && (!grid.spacing.is_finite() || grid.spacing <= 0.0)
    {
        return Err(Error::InvalidOption(
            "grid spacing must be finite and positive".into(),
        ));
    }
    if let Some(m) = options.margins {
        if !m.top.is_finite()
            || !m.right.is_finite()
            || !m.bottom.is_finite()
            || !m.left.is_finite()
            || m.top < 0.0
            || m.right < 0.0
            || m.bottom < 0.0
            || m.left < 0.0
        {
            return Err(Error::InvalidOption(
                "margins must be finite and non-negative".into(),
            ));
        }
        if m.left + m.right >= options.canvas.width || m.top + m.bottom >= options.canvas.height {
            return Err(Error::InvalidOption(
                "margins exceed canvas dimensions".into(),
            ));
        }
    }
    Ok(())
}

fn encode_pixmap_png(pixmap: &Pixmap) -> Result<Vec<u8>> {
    let mut raw = Vec::with_capacity(pixmap.pixels().len() * 4);
    for pixel in pixmap.pixels() {
        let c = pixel.demultiply();
        raw.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    let mut png = Vec::new();
    PngEncoder::new(&mut png).write_image(
        &raw,
        pixmap.width(),
        pixmap.height(),
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(png)
}

#[derive(Clone, Debug)]
struct GroupMeta {
    label: String,
    label_ts: CrdtId,
    visible: bool,
    visible_ts: CrdtId,
}

impl GroupMeta {
    fn from_group(group: &Group) -> Self {
        Self {
            label: group.label.value.clone(),
            label_ts: group.label.timestamp,
            visible: group.visible.value,
            visible_ts: group.visible.timestamp,
        }
    }

    fn merge(&mut self, group: &Group) {
        if group.label.timestamp >= self.label_ts {
            self.label = group.label.value.clone();
            self.label_ts = group.label.timestamp;
        }
        if group.visible.timestamp >= self.visible_ts {
            self.visible = group.visible.value;
            self.visible_ts = group.visible.timestamp;
        }
    }
}

struct CrdtNode {
    item_id: CrdtId,
    left_id: CrdtId,
    right_id: CrdtId,
}

/// Reconstruct CRDT linked sequence order, falling back cleanly to block order.
fn order_crdt_indices(nodes: &[CrdtNode]) -> Vec<usize> {
    if nodes.len() <= 1 {
        return (0..nodes.len()).collect();
    }
    let present: BTreeSet<CrdtId> = nodes.iter().map(|n| n.item_id).collect();
    let mut by_left: BTreeMap<CrdtId, Vec<usize>> = BTreeMap::new();
    let mut roots = Vec::new();
    for (idx, node) in nodes.iter().enumerate() {
        if node.left_id.is_zero() || !present.contains(&node.left_id) {
            roots.push(idx);
        } else {
            by_left.entry(node.left_id).or_default().push(idx);
        }
    }

    let sort_siblings = |siblings: &mut Vec<usize>| {
        if siblings.len() <= 1 {
            return;
        }
        // An item whose right_id points to another sibling was inserted before that sibling.
        let mut ordered = Vec::with_capacity(siblings.len());
        let mut remaining = siblings.clone();
        while !remaining.is_empty() {
            let pos = remaining
                .iter()
                .position(|&cand| {
                    let cand_id = nodes[cand].item_id;
                    !remaining
                        .iter()
                        .any(|&other| other != cand && nodes[other].right_id == cand_id)
                })
                .unwrap_or(0);
            ordered.push(remaining.remove(pos));
        }
        *siblings = ordered;
    };

    sort_siblings(&mut roots);
    for siblings in by_left.values_mut() {
        sort_siblings(siblings);
    }

    let mut result = Vec::with_capacity(nodes.len());
    let mut visited = vec![false; nodes.len()];
    let mut stack: Vec<usize> = roots.into_iter().rev().collect();
    while let Some(idx) = stack.pop() {
        if visited[idx] {
            continue;
        }
        visited[idx] = true;
        result.push(idx);
        if let Some(children) = by_left.get(&nodes[idx].item_id) {
            for &child in children.iter().rev() {
                if !visited[child] {
                    stack.push(child);
                }
            }
        }
    }
    for (idx, was_visited) in visited.iter().enumerate() {
        if !was_visited {
            result.push(idx);
        }
    }
    result
}

/// Resolve layers in z-order, apply `LayerFilter`, and return ordered `(LineItem, Line)` per layer.
fn collect_filtered_layers<'a>(
    scene: &'a Scene,
    filter: &LayerFilter,
) -> Vec<Vec<(&'a LineItem, &'a Line)>> {
    let mut groups: BTreeMap<CrdtId, GroupMeta> = BTreeMap::new();
    let mut parents: BTreeMap<CrdtId, CrdtId> = BTreeMap::new();
    let mut group_children: BTreeMap<CrdtId, Vec<(CrdtNode, CrdtId)>> = BTreeMap::new();
    let mut lines_by_parent: BTreeMap<CrdtId, Vec<(CrdtNode, &'a LineItem, &'a Line)>> =
        BTreeMap::new();
    let mut parent_appearance_order: Vec<CrdtId> = Vec::new();
    let mut seen_line_parents: BTreeSet<CrdtId> = BTreeSet::new();

    for block in &scene.blocks {
        match &block.data {
            BlockData::Node(group) => {
                groups
                    .entry(group.node_id)
                    .and_modify(|meta| meta.merge(group))
                    .or_insert_with(|| GroupMeta::from_group(group));
            }
            BlockData::Tree(tree) => {
                if !tree.parent_id.is_zero() {
                    parents.insert(tree.tree_id, tree.parent_id);
                }
            }
            BlockData::Group(gi) => {
                if gi.item.deleted_length > 0 {
                    continue;
                }
                if let Some(child_id) = gi.item.value {
                    parents.insert(child_id, gi.parent_id);
                    group_children.entry(gi.parent_id).or_default().push((
                        CrdtNode {
                            item_id: gi.item.item_id,
                            left_id: gi.item.left_id,
                            right_id: gi.item.right_id,
                        },
                        child_id,
                    ));
                }
            }
            BlockData::Line(li) => {
                if li.item.deleted_length > 0 {
                    continue;
                }
                let Some(line) = li.item.value.as_ref() else {
                    continue;
                };
                if seen_line_parents.insert(li.parent_id) {
                    parent_appearance_order.push(li.parent_id);
                }
                lines_by_parent.entry(li.parent_id).or_default().push((
                    CrdtNode {
                        item_id: li.item.item_id,
                        left_id: li.item.left_id,
                        right_id: li.item.right_id,
                    },
                    li,
                    line,
                ));
            }
            _ => {}
        }
    }

    // Build z-ordered list of group IDs by walking the group tree from roots.
    let mut ordered_layers: Vec<CrdtId> = Vec::new();
    let mut visited_groups: BTreeSet<CrdtId> = BTreeSet::new();
    let root_id = CrdtId { part1: 0, part2: 1 };
    collect_group_order(
        root_id,
        &group_children,
        &mut visited_groups,
        &mut ordered_layers,
    );
    // Append any parent IDs referenced by lines that were not reachable from root.
    for parent_id in parent_appearance_order {
        if visited_groups.insert(parent_id) {
            ordered_layers.push(parent_id);
        }
    }

    let mut result = Vec::new();
    for layer_id in ordered_layers {
        let Some(entries) = lines_by_parent.remove(&layer_id) else {
            continue;
        };
        if !layer_matches_filter(layer_id, &groups, &parents, filter) {
            continue;
        }
        let nodes: Vec<CrdtNode> = entries
            .iter()
            .map(|(n, _, _)| CrdtNode {
                item_id: n.item_id,
                left_id: n.left_id,
                right_id: n.right_id,
            })
            .collect();
        let order = order_crdt_indices(&nodes);
        let ordered_lines = order
            .into_iter()
            .map(|idx| (entries[idx].1, entries[idx].2))
            .collect();
        result.push(ordered_lines);
    }
    result
}

fn collect_group_order(
    node_id: CrdtId,
    group_children: &BTreeMap<CrdtId, Vec<(CrdtNode, CrdtId)>>,
    visited: &mut BTreeSet<CrdtId>,
    out: &mut Vec<CrdtId>,
) {
    if !visited.insert(node_id) {
        return;
    }
    out.push(node_id);
    if let Some(children) = group_children.get(&node_id) {
        let nodes: Vec<CrdtNode> = children
            .iter()
            .map(|(n, _)| CrdtNode {
                item_id: n.item_id,
                left_id: n.left_id,
                right_id: n.right_id,
            })
            .collect();
        for idx in order_crdt_indices(&nodes) {
            let child_id = children[idx].1;
            collect_group_order(child_id, group_children, visited, out);
        }
    }
}

fn layer_matches_filter(
    layer_id: CrdtId,
    groups: &BTreeMap<CrdtId, GroupMeta>,
    parents: &BTreeMap<CrdtId, CrdtId>,
    filter: &LayerFilter,
) -> bool {
    match filter {
        LayerFilter::All => true,
        LayerFilter::Visible => {
            let mut cur = layer_id;
            let mut seen = BTreeSet::new();
            while seen.insert(cur) {
                if let Some(meta) = groups.get(&cur)
                    && !meta.visible
                {
                    return false;
                }
                match parents.get(&cur) {
                    Some(&parent) if !parent.is_zero() => cur = parent,
                    _ => break,
                }
            }
            true
        }
        LayerFilter::Names(names) => {
            let mut cur = layer_id;
            let mut seen = BTreeSet::new();
            while seen.insert(cur) {
                if let Some(meta) = groups.get(&cur)
                    && !meta.label.is_empty()
                    && names.iter().any(|name| name == &meta.label)
                {
                    return true;
                }
                match parents.get(&cur) {
                    Some(&parent) if !parent.is_zero() => cur = parent,
                    _ => break,
                }
            }
            false
        }
    }
}
