use remarkable_render::{
    Background, CanvasSize, CropRegion, DeviceProfile, Error, GridOverlay, LayerFilter,
    MarginOverlay, Orientation, RenderOptions, SceneSource, render_rm_to_png, render_scene_to_png,
    rmscene::{
        self, Block, BlockData, CrdtId, Group, GroupItem, Item, Line, LineItem, LwwValue, PenColor,
        PenTool, Point, Scene, SceneTree,
    },
};

const SAMPLE_RM: &[u8] = include_bytes!("fixtures/sample.rm");
const PLANNER_RM: &[u8] = include_bytes!("fixtures/oct1-notes-strokes.rm");

fn cid(part2: u64) -> CrdtId {
    CrdtId { part1: 1, part2 }
}

fn lww<T>(ts: u64, value: T) -> LwwValue<T> {
    LwwValue {
        timestamp: cid(ts),
        value,
        extra_data: Vec::new(),
        value_extra_data: Vec::new(),
        value_is_ascii: true,
    }
}

fn paper_pro_rgba(r: u8, g: u8, b: u8, a: u8) -> Vec<u8> {
    vec![0x84, 0x01, b, g, r, a]
}

fn make_point(x: f32, y: f32, width: u16, pressure: u8, speed: u16, direction: u8) -> Point {
    Point {
        x,
        y,
        speed,
        direction,
        width,
        pressure,
    }
}

fn line_block(
    parent_id: CrdtId,
    item_id: CrdtId,
    left_id: CrdtId,
    right_id: CrdtId,
    line: Line,
    extra_value_data: Vec<u8>,
) -> Block {
    Block::new(BlockData::Line(LineItem {
        parent_id,
        item: Item {
            item_id,
            left_id,
            right_id,
            deleted_length: 0,
            value: Some(line),
        },
        extra_value_data,
    }))
}

fn decode_png(bytes: &[u8]) -> image::RgbaImage {
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    image::load_from_memory(bytes).unwrap().to_rgba8()
}

#[test]
fn renders_real_rm_fixtures_and_scene_sources_without_pdf() {
    let options = RenderOptions::for_device(DeviceProfile::Remarkable2, Orientation::Portrait)
        .with_dpi(72.0)
        .with_background(Background::Paper);

    let from_slice = render_rm_to_png(SAMPLE_RM, &options).unwrap();
    let sample_vec = SAMPLE_RM.to_vec();
    let from_vec = render_rm_to_png(&sample_vec, &options).unwrap();
    let parsed = rmscene::parse(SAMPLE_RM).unwrap();
    let from_scene_source = render_rm_to_png(SceneSource::from(&parsed), &options).unwrap();
    let from_scene_fn = render_scene_to_png(&parsed, &options).unwrap();

    assert_eq!(from_slice, from_vec);
    assert_eq!(from_slice, from_scene_source);
    assert_eq!(from_slice, from_scene_fn);

    let img = decode_png(&from_slice);
    let bg = Background::Paper.rgba();
    let non_bg = img.pixels().filter(|p| p.0 != bg).count();
    assert!(non_bg > 100, "expected rendered strokes, got {non_bg}");

    // Empty bytes render cleanly to pure background.
    let empty_img = decode_png(&render_rm_to_png(&[][..], &options).unwrap());
    assert_eq!(empty_img.dimensions(), img.dimensions());
    assert!(empty_img.pixels().all(|p| p.0 == bg));

    // Real handwritten planner fixture renders cleanly too.
    let planner_img = decode_png(&render_rm_to_png(PLANNER_RM, &options).unwrap());
    assert!(planner_img.pixels().filter(|p| p.0 != bg).count() > 500);
}

#[test]
fn device_presets_orientations_dpi_zoom_and_explicit_output_size() {
    assert!(!DeviceProfile::Remarkable2.supports_color());
    assert!(DeviceProfile::PaperPro.supports_color());
    assert!(DeviceProfile::PaperProMove.supports_color());

    for (profile, orientation, expected_w, expected_h, native_dpi) in [
        (
            DeviceProfile::Remarkable2,
            Orientation::Portrait,
            1404,
            1872,
            226.0,
        ),
        (
            DeviceProfile::Remarkable2,
            Orientation::Landscape,
            1872,
            1404,
            226.0,
        ),
        (
            DeviceProfile::PaperPro,
            Orientation::Portrait,
            1620,
            2160,
            229.0,
        ),
        (
            DeviceProfile::PaperPro,
            Orientation::Landscape,
            2160,
            1620,
            229.0,
        ),
        (
            DeviceProfile::PaperProMove,
            Orientation::Portrait,
            954,
            1696,
            264.0,
        ),
        (
            DeviceProfile::PaperProMove,
            Orientation::Landscape,
            1696,
            954,
            264.0,
        ),
    ] {
        let canvas = profile.canvas(orientation);
        assert_eq!(canvas.width, f64::from(expected_w));
        assert_eq!(canvas.height, f64::from(expected_h));
        assert_eq!(canvas.native_dpi, native_dpi);
        assert_eq!(canvas.min_x(), -canvas.width / 2.0);
        assert_eq!(canvas.max_x(), canvas.width / 2.0);
        assert_eq!(canvas.min_y(), 0.0);
        assert_eq!(canvas.max_y(), canvas.height);

        // Render at half native DPI to verify aspect ratio and scaling rapidly.
        let opts = RenderOptions::default()
            .with_device(profile, orientation)
            .with_dpi(native_dpi / 2.0);
        let img = decode_png(&render_rm_to_png(&[][..], &opts).unwrap());
        assert_eq!(img.dimensions(), (expected_w / 2, expected_h / 2));
    }

    // Native DPI (dpi = None) + custom canvas + zoom + explicit output_size.
    let custom = CanvasSize::new(300.0, 200.0, 100.0);
    let native = decode_png(
        &render_rm_to_png(&[][..], &RenderOptions::default().with_canvas(custom)).unwrap(),
    );
    assert_eq!(native.dimensions(), (300, 200));

    let zoomed = decode_png(
        &render_rm_to_png(
            &[][..],
            &RenderOptions::default()
                .with_canvas(custom)
                .with_dpi(50.0)
                .with_zoom(2.0),
        )
        .unwrap(),
    );
    assert_eq!(zoomed.dimensions(), (300, 200));

    let explicit = decode_png(
        &render_rm_to_png(
            &[][..],
            &RenderOptions::default()
                .with_canvas(custom)
                .with_dpi(50.0)
                .with_zoom(3.0)
                .with_output_size(123, 77),
        )
        .unwrap(),
    );
    assert_eq!(explicit.dimensions(), (123, 77));
}

#[test]
fn backgrounds_render_exact_paper_white_transparent_and_custom_rgba() {
    let custom = CanvasSize::new(200.0, 200.0, 100.0);
    let mut scene = Scene::default();
    scene.blocks.push(line_block(
        cid(1),
        cid(2),
        CrdtId::default(),
        CrdtId::default(),
        Line {
            tool: PenTool(4),   // Fineliner
            color: PenColor(7), // Red
            thickness_scale: 2.0,
            points: vec![
                make_point(-40.0, 100.0, 32, 255, 10, 0),
                make_point(40.0, 100.0, 32, 255, 10, 0),
            ],
            ..Line::default()
        },
        Vec::new(),
    ));

    for bg in [
        Background::Paper,
        Background::White,
        Background::Transparent,
        Background::Rgba([20, 40, 60, 128]),
    ] {
        let opts = RenderOptions::default()
            .with_canvas(custom)
            .with_background(bg);
        let img = decode_png(&render_scene_to_png(&scene, &opts).unwrap());
        // Corner pixel untouched by centered stroke should match exact background straight RGBA.
        assert_eq!(img.get_pixel(5, 5).0, bg.rgba(), "mismatch for {bg:?}");
        // Center pixel on the red fineliner stroke should be opaque red-ish.
        let center = img.get_pixel(100, 100).0;
        assert!(center[0] > 150 && center[1] < 90 && center[3] == 255);
    }
}

#[test]
fn coordinate_grid_and_margin_overlays_render_axes_ticks_and_guides() {
    // Test both small (1x font) and large (2x font) canvases and decimal tick spacing.
    let small = CanvasSize::new(400.0, 400.0, 100.0);
    let opts = RenderOptions::default()
        .with_canvas(small)
        .with_background(Background::White)
        .with_grid(GridOverlay::default())
        .with_margins(MarginOverlay::uniform(40.0));
    let img = decode_png(&render_rm_to_png(&[][..], &opts).unwrap());
    assert_eq!(img.dimensions(), (400, 400));

    // x = 0 center-origin axis runs vertically down pixel x = 200 in red tint.
    let axis_px = img.get_pixel(200, 250).0;
    assert!(
        axis_px[0] > axis_px[1] + 20 && axis_px[0] > axis_px[2] + 20,
        "expected red center-origin axis at x=200, got {axis_px:?}"
    );

    // Major horizontal line at y = 200 has blue-slate tint away from the center axis.
    let grid_px = img.get_pixel(130, 200).0;
    assert!(
        grid_px[2] > grid_px[0] + 5,
        "expected blue-gray grid line at y=200, got {grid_px:?}"
    );

    // Top tick labels and left tick labels draw non-white dark text pixels near edges.
    let img_ref = &img;
    let top_label_ink = (0..400)
        .flat_map(|x| (0..20).map(move |y| img_ref.get_pixel(x, y).0))
        .filter(|p| p[0] < 100 && p[1] < 100 && p[2] < 130)
        .count();
    let left_label_ink = (0..35)
        .flat_map(|x| (25..400).map(move |y| img_ref.get_pixel(x, y).0))
        .filter(|p| p[0] < 100 && p[1] < 100 && p[2] < 130)
        .count();
    assert!(top_label_ink > 20, "expected X tick labels along top edge");
    assert!(
        left_label_ink > 20,
        "expected Y tick labels along left edge"
    );

    // Margin guide at x = 40 (left margin) has dashed magenta pixels along y in [40..360].
    let magenta_hits = (45..355)
        .filter(|&y| {
            let p = img.get_pixel(40, y).0;
            p[0] > 180 && p[1] < 160 && p[2] > 100
        })
        .count();
    assert!(
        magenta_hits > 50,
        "expected dashed magenta margin guide at x=40, got {magenta_hits}"
    );

    // Grid with show_labels = false and show_origin_axis = false omits red axis & label text.
    let minimal_grid = RenderOptions::default()
        .with_canvas(small)
        .with_background(Background::White)
        .with_grid(GridOverlay {
            spacing: 50.5,
            major_every: 2,
            show_labels: false,
            show_origin_axis: false,
        });
    let no_axis_img = decode_png(&render_rm_to_png(&[][..], &minimal_grid).unwrap());
    let no_axis_px = no_axis_img.get_pixel(200, 250).0;
    assert!(
        no_axis_px[2] >= no_axis_px[0],
        "origin axis should not be red when disabled: {no_axis_px:?}"
    );

    // Large canvas (>= 1200px) exercises 2x bitmap font scaling and decimal tick formatting.
    let large_opts = RenderOptions::default()
        .with_canvas(CanvasSize::new(1200.0, 1200.0, 100.0))
        .with_background(Background::White)
        .with_grid(GridOverlay {
            spacing: 125.5,
            major_every: 2,
            show_labels: true,
            show_origin_axis: true,
        });
    let large_img = decode_png(&render_rm_to_png(&[][..], &large_opts).unwrap());
    assert_eq!(large_img.dimensions(), (1200, 1200));
}

#[test]
fn layer_isolation_visibility_nested_subgroups_tombstones_and_crdt_order() {
    let root = CrdtId { part1: 0, part2: 1 };
    let layer_ink = cid(10);
    let layer_hidden = cid(20);
    let layer_parent = cid(30);
    let layer_child = cid(31);
    let layer_hidden_parent = cid(40);
    let layer_hidden_child = cid(41);
    let layer_deleted = cid(50);

    let mut scene = Scene::default();
    // Group definitions (including LWW update on layer_ink).
    scene
        .blocks
        .push(Block::new(BlockData::Node(Box::new(Group {
            node_id: layer_ink,
            label: lww(1, "OldName".into()),
            visible: lww(1, false),
            ..Group::default()
        }))));
    scene
        .blocks
        .push(Block::new(BlockData::Node(Box::new(Group {
            node_id: layer_ink,
            label: lww(2, "Ink".into()),
            visible: lww(2, true),
            ..Group::default()
        }))));
    scene
        .blocks
        .push(Block::new(BlockData::Node(Box::new(Group {
            node_id: layer_hidden,
            label: lww(3, "HiddenGuide".into()),
            visible: lww(3, false),
            ..Group::default()
        }))));
    scene
        .blocks
        .push(Block::new(BlockData::Node(Box::new(Group {
            node_id: layer_parent,
            label: lww(4, "Character".into()),
            visible: lww(4, true),
            ..Group::default()
        }))));
    scene
        .blocks
        .push(Block::new(BlockData::Node(Box::new(Group {
            node_id: layer_child,
            label: lww(5, "Details".into()),
            visible: lww(5, true),
            ..Group::default()
        }))));
    scene
        .blocks
        .push(Block::new(BlockData::Node(Box::new(Group {
            node_id: layer_hidden_parent,
            label: lww(6, "HiddenParent".into()),
            visible: lww(6, false),
            ..Group::default()
        }))));
    scene
        .blocks
        .push(Block::new(BlockData::Node(Box::new(Group {
            node_id: layer_hidden_child,
            label: lww(7, "VisibleChild".into()),
            visible: lww(7, true),
            ..Group::default()
        }))));

    // Parent links via SceneTree + GroupItem sequence.
    scene.blocks.push(Block::new(BlockData::Tree(SceneTree {
        tree_id: layer_child,
        node_id: layer_child,
        is_update: false,
        parent_id: layer_parent,
        parent_extra_data: Vec::new(),
    })));
    scene.blocks.push(Block::new(BlockData::Tree(SceneTree {
        tree_id: layer_hidden_child,
        node_id: layer_hidden_child,
        is_update: false,
        parent_id: layer_hidden_parent,
        parent_extra_data: Vec::new(),
    })));
    for (item_id, left_id, right_id, parent_id, child_id, deleted_length) in [
        (
            cid(100),
            CrdtId::default(),
            CrdtId::default(),
            root,
            layer_ink,
            0,
        ),
        (cid(101), cid(100), CrdtId::default(), root, layer_hidden, 0),
        (cid(102), cid(101), CrdtId::default(), root, layer_parent, 0),
        (
            cid(103),
            cid(102),
            CrdtId::default(),
            root,
            layer_deleted,
            1,
        ),
        (
            cid(104),
            CrdtId::default(),
            CrdtId::default(),
            layer_parent,
            layer_child,
            0,
        ),
    ] {
        scene.blocks.push(Block::new(BlockData::Group(GroupItem {
            parent_id,
            item: Item {
                item_id,
                left_id,
                right_id,
                deleted_length,
                value: Some(child_id),
            },
            extra_value_data: Vec::new(),
        })));
    }

    // Strokes placed at distinct horizontal bands so pixel probes check each layer independently.
    // y = 40: "Ink" (red) + CRDT out-of-order overlap at y = 40, x = 0:
    //   Black stroke (id 201, left = 0, right = 0) appears FIRST in blocks,
    //   Yellow stroke (id 202, left = 0, right = 201) appears SECOND in blocks,
    //   so CRDT order puts Yellow BEFORE Black -> Black renders on top!
    scene.blocks.push(line_block(
        layer_ink,
        cid(201),
        CrdtId::default(),
        CrdtId::default(),
        Line {
            tool: PenTool(4),
            color: PenColor(0), // Black
            thickness_scale: 3.0,
            points: vec![
                make_point(-20.0, 40.0, 48, 255, 0, 0),
                make_point(20.0, 40.0, 48, 255, 0, 0),
            ],
            ..Line::default()
        },
        Vec::new(),
    ));
    scene.blocks.push(line_block(
        layer_ink,
        cid(202),
        CrdtId::default(),
        cid(201),
        Line {
            tool: PenTool(4),
            color: PenColor(3), // Yellow
            thickness_scale: 3.0,
            points: vec![
                make_point(-20.0, 40.0, 48, 255, 0, 0),
                make_point(20.0, 40.0, 48, 255, 0, 0),
            ],
            ..Line::default()
        },
        Vec::new(),
    ));
    // Tombstone line in Ink at y = 80 (must never render).
    scene.blocks.push(Block::new(BlockData::Line(LineItem {
        parent_id: layer_ink,
        item: Item {
            item_id: cid(203),
            left_id: cid(201),
            right_id: CrdtId::default(),
            deleted_length: 1,
            value: Some(Line {
                tool: PenTool(4),
                color: PenColor(7),
                thickness_scale: 3.0,
                points: vec![
                    make_point(-40.0, 80.0, 48, 255, 0, 0),
                    make_point(40.0, 80.0, 48, 255, 0, 0),
                ],
                ..Line::default()
            }),
        },
        extra_value_data: Vec::new(),
    })));
    // Empty tombstone (value = None).
    scene.blocks.push(Block::new(BlockData::Line(LineItem {
        parent_id: layer_ink,
        item: Item {
            item_id: cid(204),
            left_id: cid(203),
            right_id: CrdtId::default(),
            deleted_length: 0,
            value: None,
        },
        extra_value_data: Vec::new(),
    })));

    // y = 120: "HiddenGuide" (blue).
    scene.blocks.push(line_block(
        layer_hidden,
        cid(210),
        CrdtId::default(),
        CrdtId::default(),
        Line {
            tool: PenTool(4),
            color: PenColor(6), // Blue
            thickness_scale: 3.0,
            points: vec![
                make_point(-40.0, 120.0, 48, 255, 0, 0),
                make_point(40.0, 120.0, 48, 255, 0, 0),
            ],
            ..Line::default()
        },
        Vec::new(),
    ));

    // y = 160: nested subgroup "Details" under "Character" (green).
    scene.blocks.push(line_block(
        layer_child,
        cid(220),
        CrdtId::default(),
        CrdtId::default(),
        Line {
            tool: PenTool(4),
            color: PenColor(4), // Green
            thickness_scale: 3.0,
            points: vec![
                make_point(-40.0, 160.0, 48, 255, 0, 0),
                make_point(40.0, 160.0, 48, 255, 0, 0),
            ],
            ..Line::default()
        },
        Vec::new(),
    ));

    // y = 200: visible child under hidden parent (must be hidden under LayerFilter::Visible).
    scene.blocks.push(line_block(
        layer_hidden_child,
        cid(230),
        CrdtId::default(),
        CrdtId::default(),
        Line {
            tool: PenTool(4),
            color: PenColor(7), // Red
            thickness_scale: 3.0,
            points: vec![
                make_point(-40.0, 200.0, 48, 255, 0, 0),
                make_point(40.0, 200.0, 48, 255, 0, 0),
            ],
            ..Line::default()
        },
        Vec::new(),
    ));

    let base_opts = RenderOptions::default()
        .with_canvas(CanvasSize::new(200.0, 240.0, 100.0))
        .with_background(Background::White);

    // Visible filter: Ink (black on top of yellow) + Details (green); HiddenGuide & HiddenParent hidden; tombstones skipped.
    let visible_img = decode_png(&render_scene_to_png(&scene, &base_opts).unwrap());
    assert_eq!(visible_img.get_pixel(100, 40).0, [0, 0, 0, 255]); // Black on top via CRDT order!
    assert_eq!(visible_img.get_pixel(100, 80).0, [255, 255, 255, 255]); // Tombstone skipped
    assert_eq!(visible_img.get_pixel(100, 120).0, [255, 255, 255, 255]); // HiddenGuide skipped
    assert_eq!(visible_img.get_pixel(100, 160).0, [0, 255, 0, 255]); // Details visible
    assert_eq!(visible_img.get_pixel(100, 200).0, [255, 255, 255, 255]); // Hidden ancestor hides child

    // All filter: includes HiddenGuide and HiddenParent's child.
    let all_img = decode_png(
        &render_scene_to_png(
            &scene,
            &base_opts.clone().with_layer_filter(LayerFilter::All),
        )
        .unwrap(),
    );
    assert_eq!(all_img.get_pixel(100, 120).0, [78, 105, 201, 255]);
    assert_eq!(all_img.get_pixel(100, 200).0, [179, 62, 57, 255]);

    // Isolate hidden layer by name.
    let hidden_only = decode_png(
        &render_scene_to_png(&scene, &base_opts.clone().with_layer("HiddenGuide")).unwrap(),
    );
    assert_eq!(hidden_only.get_pixel(100, 40).0, [255, 255, 255, 255]);
    assert_eq!(hidden_only.get_pixel(100, 120).0, [78, 105, 201, 255]);
    assert_eq!(hidden_only.get_pixel(100, 160).0, [255, 255, 255, 255]);

    // Isolate parent layer "Character" -> includes nested subgroup "Details".
    let char_only = decode_png(
        &render_scene_to_png(&scene, &base_opts.clone().with_layer("Character")).unwrap(),
    );
    assert_eq!(char_only.get_pixel(100, 40).0, [255, 255, 255, 255]);
    assert_eq!(char_only.get_pixel(100, 160).0, [0, 255, 0, 255]);

    // Isolate multiple layers.
    let two_layers = decode_png(
        &render_scene_to_png(
            &scene,
            &base_opts.clone().with_layers(["Ink", "HiddenGuide"]),
        )
        .unwrap(),
    );
    assert_eq!(two_layers.get_pixel(100, 40).0, [0, 0, 0, 255]);
    assert_eq!(two_layers.get_pixel(100, 120).0, [78, 105, 201, 255]);
    assert_eq!(two_layers.get_pixel(100, 160).0, [255, 255, 255, 255]);
}

#[test]
fn crop_coordinate_space_and_normalized_regions_with_zoom() {
    let canvas = CanvasSize::new(600.0, 800.0, 100.0);
    let mut scene = Scene::default();
    // Red dot at (-150, 200) (top-left quadrant: normalized x = 0.25, y = 0.25).
    scene.blocks.push(line_block(
        cid(1),
        cid(2),
        CrdtId::default(),
        CrdtId::default(),
        Line {
            tool: PenTool(4),
            color: PenColor(7), // Red
            thickness_scale: 4.0,
            points: vec![make_point(-150.0, 200.0, 80, 255, 0, 0)],
            ..Line::default()
        },
        Vec::new(),
    ));
    // Blue dot at (150, 600) (bottom-right quadrant: normalized x = 0.75, y = 0.75).
    scene.blocks.push(line_block(
        cid(1),
        cid(3),
        cid(2),
        CrdtId::default(),
        Line {
            tool: PenTool(4),
            color: PenColor(6), // Blue
            thickness_scale: 4.0,
            points: vec![make_point(150.0, 600.0, 80, 255, 0, 0)],
            ..Line::default()
        },
        Vec::new(),
    ));

    // Coordinate-space crop around (-200, 150, 100, 100) with 2x zoom -> 200x200 px, centered on red dot.
    let coord_opts = RenderOptions::default()
        .with_canvas(canvas)
        .with_background(Background::White)
        .with_crop(CropRegion::Coordinates {
            x: -200.0,
            y: 150.0,
            width: 100.0,
            height: 100.0,
        })
        .with_zoom(2.0)
        .with_grid(GridOverlay {
            spacing: 50.0,
            major_every: 1,
            show_labels: true,
            show_origin_axis: true,
        });
    let coord_img = decode_png(&render_scene_to_png(&scene, &coord_opts).unwrap());
    assert_eq!(coord_img.dimensions(), (200, 200));
    // (105, 105) lies inside the radius-20px red dot just off the (100, 100) grid intersection.
    let dot_px = coord_img.get_pixel(105, 105).0;
    assert!(
        dot_px[0] > 150 && dot_px[2] < 90,
        "expected red dot near crop center, got {dot_px:?}"
    );
    // And (100, 100) shows the grid line crossing at (-150, 200).
    assert_ne!(coord_img.get_pixel(100, 100).0, dot_px);
    let has_blue = coord_img
        .pixels()
        .any(|p| p.0[2] > 180 && p.0[0] < 90 && p.0[1] < 120);
    assert!(!has_blue, "blue dot should be outside coordinate crop");

    // Normalized crop covering bottom-right quadrant [0.5..1.0, 0.5..1.0] -> 300x400 px.
    let norm_opts = RenderOptions::default()
        .with_canvas(canvas)
        .with_background(Background::White)
        .with_crop(CropRegion::Normalized {
            x: 0.5,
            y: 0.5,
            width: 0.5,
            height: 0.5,
        });
    let norm_img = decode_png(&render_scene_to_png(&scene, &norm_opts).unwrap());
    assert_eq!(norm_img.dimensions(), (300, 400));
    // Blue dot at (150, 600) maps to (150, 200) inside the bottom-right crop.
    let blue_px = norm_img.get_pixel(150, 200).0;
    assert!(
        blue_px[2] > 180 && blue_px[0] < 100,
        "expected blue dot at normalized crop center, got {blue_px:?}"
    );
    let has_red = norm_img
        .pixels()
        .any(|p| p.0[0] > 160 && p.0[1] < 80 && p.0[2] < 80);
    assert!(!has_red, "red dot should be outside normalized crop");
}

#[test]
fn brush_fidelity_pencil_grain_and_pressure_modulation() {
    let canvas = CanvasSize::new(320.0, 200.0, 100.0);
    let make_pencil_points = |y: f32, pressure: u8| -> Vec<Point> {
        (0..=20)
            .map(|i| make_point(-100.0 + i as f32 * 10.0, y, 64, pressure, 20, 0))
            .collect()
    };

    let mut scene = Scene::default();
    // Low-pressure pencil at y = 50.
    scene.blocks.push(line_block(
        cid(1),
        cid(2),
        CrdtId::default(),
        CrdtId::default(),
        Line {
            tool: PenTool(1), // Pencil
            color: PenColor(0),
            thickness_scale: 2.0,
            points: make_pencil_points(50.0, 64),
            ..Line::default()
        },
        Vec::new(),
    ));
    // High-pressure pencil at y = 110.
    scene.blocks.push(line_block(
        cid(1),
        cid(3),
        cid(2),
        CrdtId::default(),
        Line {
            tool: PenTool(1), // Pencil
            color: PenColor(0),
            thickness_scale: 2.0,
            points: make_pencil_points(110.0, 240),
            ..Line::default()
        },
        Vec::new(),
    ));
    // Mechanical pencil at y = 160.
    scene.blocks.push(line_block(
        cid(1),
        cid(4),
        cid(3),
        CrdtId::default(),
        Line {
            tool: PenTool(7), // MechanicalPencil
            color: PenColor(0),
            thickness_scale: 2.0,
            points: make_pencil_points(160.0, 140),
            ..Line::default()
        },
        Vec::new(),
    ));

    let opts = RenderOptions::default()
        .with_canvas(canvas)
        .with_background(Background::White);
    let png1 = render_scene_to_png(&scene, &opts).unwrap();
    let png2 = render_scene_to_png(&scene, &opts).unwrap();
    assert_eq!(png1, png2, "pencil grain must be deterministic");

    let img = decode_png(&png1);
    let sample_band = |y: u32| -> (f64, f64) {
        let vals: Vec<f64> = (90..230)
            .map(|x| f64::from(img.get_pixel(x, y).0[0]))
            .collect();
        let mean = vals.iter().sum::<f64>() / vals.len() as f64;
        let variance = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / vals.len() as f64;
        (mean, variance)
    };

    let (low_mean, low_var) = sample_band(50);
    let (high_mean, _high_var) = sample_band(110);
    let (mech_mean, mech_var) = sample_band(160);

    assert!(
        high_mean + 40.0 < low_mean,
        "high-pressure pencil ({high_mean:.1}) must be darker than low-pressure ({low_mean:.1})"
    );
    assert!(
        low_var > 25.0,
        "pencil stroke should show paper-tooth grain variance, got {low_var:.2}"
    );
    assert!(
        mech_mean < 245.0 && mech_var > 5.0,
        "mechanical pencil should render textured graphite, mean={mech_mean:.1}, var={mech_var:.2}"
    );
}

#[test]
fn brush_fidelity_calligraphy_nib_anisotropy_and_paintbrush_intensity() {
    let canvas = CanvasSize::new(360.0, 300.0, 100.0);

    // Calligraphy: 35° nib angle -> stroke along ~35° is thin, stroke along ~125° is thick.
    let nib_rad = 35.0_f32.to_radians();
    let perp_rad = nib_rad + std::f32::consts::FRAC_PI_2;
    let stroke_along = |cx: f32, cy: f32, angle: f32, pressure: u8| -> Vec<Point> {
        let (dx, dy) = (angle.cos(), angle.sin());
        (-5..=5)
            .map(|i| {
                make_point(
                    cx + dx * i as f32 * 8.0,
                    cy + dy * i as f32 * 8.0,
                    72,
                    pressure,
                    10,
                    0,
                )
            })
            .collect()
    };

    let mut cal_scene = Scene::default();
    // Parallel to nib at (-90, 90)
    cal_scene.blocks.push(line_block(
        cid(1),
        cid(2),
        CrdtId::default(),
        CrdtId::default(),
        Line {
            tool: PenTool(21), // Calligraphy
            color: PenColor(0),
            thickness_scale: 2.0,
            points: stroke_along(-90.0, 90.0, nib_rad, 200),
            ..Line::default()
        },
        Vec::new(),
    ));
    // Perpendicular to nib at (90, 90)
    cal_scene.blocks.push(line_block(
        cid(1),
        cid(3),
        cid(2),
        CrdtId::default(),
        Line {
            tool: PenTool(21), // Calligraphy
            color: PenColor(0),
            thickness_scale: 2.0,
            points: stroke_along(90.0, 90.0, perp_rad, 200),
            ..Line::default()
        },
        Vec::new(),
    ));
    // Low-pressure perpendicular at (90, 220)
    cal_scene.blocks.push(line_block(
        cid(1),
        cid(4),
        cid(3),
        CrdtId::default(),
        Line {
            tool: PenTool(21), // Calligraphy
            color: PenColor(0),
            thickness_scale: 2.0,
            points: stroke_along(90.0, 220.0, perp_rad, 40),
            ..Line::default()
        },
        Vec::new(),
    ));

    let cal_img = decode_png(
        &render_scene_to_png(
            &cal_scene,
            &RenderOptions::default()
                .with_canvas(canvas)
                .with_background(Background::Transparent),
        )
        .unwrap(),
    );
    let cal_ref = &cal_img;
    let count_ink = |x0: u32, y0: u32, x1: u32, y1: u32| -> usize {
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| cal_ref.get_pixel(x, y).0[3]))
            .filter(|&a| a > 128)
            .count()
    };
    let parallel_area = count_ink(20, 20, 160, 160);
    let perp_area = count_ink(200, 20, 340, 160);
    let low_pressure_area = count_ink(200, 160, 340, 290);
    assert!(
        perp_area > parallel_area * 2,
        "calligraphy perpendicular ({perp_area}) must be much wider than parallel ({parallel_area})"
    );
    assert!(
        perp_area > (low_pressure_area as f64 * 1.4) as usize,
        "calligraphy high pressure ({perp_area}) must be wider than low pressure ({low_pressure_area})"
    );

    // Paintbrush: low-pressure fast vs high-pressure slow on Transparent background.
    let mut pb_scene = Scene::default();
    pb_scene.blocks.push(line_block(
        cid(1),
        cid(10),
        CrdtId::default(),
        CrdtId::default(),
        Line {
            tool: PenTool(12),  // Paintbrush
            color: PenColor(6), // Blue
            thickness_scale: 2.0,
            points: (0..=12)
                .map(|i| make_point(-100.0 + i as f32 * 16.0, 80.0, 64, 50, 220, 32))
                .collect(),
            ..Line::default()
        },
        Vec::new(),
    ));
    pb_scene.blocks.push(line_block(
        cid(1),
        cid(11),
        cid(10),
        CrdtId::default(),
        Line {
            tool: PenTool(12),  // Paintbrush
            color: PenColor(6), // Blue
            thickness_scale: 2.0,
            points: (0..=12)
                .map(|i| make_point(-100.0 + i as f32 * 16.0, 200.0, 64, 245, 10, 0))
                .collect(),
            ..Line::default()
        },
        Vec::new(),
    ));

    let pb_img = decode_png(
        &render_scene_to_png(
            &pb_scene,
            &RenderOptions::default()
                .with_canvas(canvas)
                .with_background(Background::Transparent),
        )
        .unwrap(),
    );
    let pb_ref = &pb_img;
    let measure_row_band = |cy: u32| -> (usize, f64) {
        let alphas: Vec<u8> = ((cy - 30)..(cy + 30))
            .flat_map(|y| (110..250).map(move |x| pb_ref.get_pixel(x, y).0[3]))
            .filter(|&a| a > 0)
            .collect();
        let mean_a = alphas.iter().map(|&a| f64::from(a)).sum::<f64>() / alphas.len().max(1) as f64;
        (alphas.len(), mean_a)
    };
    let (light_area, light_alpha) = measure_row_band(80);
    let (heavy_area, heavy_alpha) = measure_row_band(200);
    assert!(
        heavy_area > (light_area as f64 * 1.5) as usize,
        "paintbrush heavy pressure ({heavy_area}) must be wider than light ({light_area})"
    );
    assert!(
        heavy_alpha > light_alpha + 80.0,
        "paintbrush heavy intensity ({heavy_alpha:.1}) must exceed light ({light_alpha:.1})"
    );
    // Transparent background must stay transparent away from strokes (no white halo).
    assert_eq!(pb_img.get_pixel(10, 10).0, [0, 0, 0, 0]);
}

#[test]
fn brush_fidelity_translucent_shader_highlighter_stacking_and_paper_pro_rgba() {
    let canvas = CanvasSize::new(320.0, 260.0, 100.0);
    let mut scene = Scene::default();

    // 1. Paper Pro RGBA Highlighter (coral orange, alpha = 90) with multiple collinear points
    //    to verify no vertex double-darkening along a single stroke.
    scene.blocks.push(line_block(
        cid(1),
        cid(10),
        CrdtId::default(),
        CrdtId::default(),
        Line {
            tool: PenTool(18), // Highlighter
            color: PenColor(9),
            thickness_scale: 1.0,
            points: (0..=8)
                .map(|i| make_point(-100.0 + i as f32 * 25.0, 60.0, 120, 200, 10, 0))
                .collect(),
            ..Line::default()
        },
        paper_pro_rgba(240, 110, 30, 90),
    ));

    // 2. Three overlapping Paper Pro RGBA Shader strokes (teal, alpha = 55):
    //    x in [-120..120] -> 1 pass; x in [-60..120] -> 2 passes; x in [20..120] -> 3 passes.
    //    Pass 3 also varies width to exercise variable-width buffered shader rasterization.
    let teal = paper_pro_rgba(24, 150, 175, 55);
    scene.blocks.push(line_block(
        cid(1),
        cid(11),
        cid(10),
        CrdtId::default(),
        Line {
            tool: PenTool(23), // Shader
            color: PenColor(11),
            thickness_scale: 1.0,
            points: vec![
                make_point(-120.0, 160.0, 160, 180, 10, 0),
                make_point(120.0, 160.0, 160, 180, 10, 0),
            ],
            ..Line::default()
        },
        teal.clone(),
    ));
    scene.blocks.push(line_block(
        cid(1),
        cid(12),
        cid(11),
        CrdtId::default(),
        Line {
            tool: PenTool(23), // Shader
            color: PenColor(11),
            thickness_scale: 1.0,
            points: vec![
                make_point(-60.0, 160.0, 160, 180, 10, 0),
                make_point(120.0, 160.0, 160, 180, 10, 0),
            ],
            ..Line::default()
        },
        teal.clone(),
    ));
    scene.blocks.push(line_block(
        cid(1),
        cid(13),
        cid(12),
        CrdtId::default(),
        Line {
            tool: PenTool(23), // Shader (varying width)
            color: PenColor(11),
            thickness_scale: 1.0,
            points: vec![
                make_point(20.0, 160.0, 140, 200, 10, 0),
                make_point(70.0, 160.0, 176, 220, 10, 0),
                make_point(120.0, 160.0, 160, 200, 10, 0),
            ],
            ..Line::default()
        },
        teal,
    ));

    // 3. Black Fineliner stroke crossing vertically through BOTH highlighter and shader,
    //    added BEFORE the highlighter in CRDT? No, added after, and even if added BEFORE,
    //    translucent underlays render beneath pen ink!
    scene.blocks.push(line_block(
        cid(1),
        cid(9),
        CrdtId::default(),
        cid(10),
        Line {
            tool: PenTool(4), // Fineliner
            color: PenColor(0),
            thickness_scale: 2.0,
            points: vec![
                make_point(0.0, 20.0, 24, 255, 0, 0),
                make_point(0.0, 220.0, 24, 255, 0, 0),
            ],
            ..Line::default()
        },
        Vec::new(),
    ));

    // Render on Transparent background to verify exact alpha stacking directly.
    let img = decode_png(
        &render_scene_to_png(
            &scene,
            &RenderOptions::default()
                .with_canvas(canvas)
                .with_background(Background::Transparent),
        )
        .unwrap(),
    );

    // Highlighter hue matches coral orange (R >> G > B) and has uniform alpha at vertex vs midpoint.
    let hl_vertex = img.get_pixel(110, 60).0; // world x = -50 (exact vertex)
    let hl_mid = img.get_pixel(98, 60).0; // world x = -62 (midpoint)
    assert!(
        hl_vertex[0] > 220 && hl_vertex[1] < 130 && hl_vertex[2] < 50,
        "expected Paper Pro coral highlighter hue, got {hl_vertex:?}"
    );
    assert_eq!(
        hl_vertex[3], hl_mid[3],
        "single highlighter stroke must not double-darken at vertices: {hl_vertex:?} vs {hl_mid:?}"
    );
    assert!((85..=95).contains(&hl_vertex[3]), "alpha={}", hl_vertex[3]);

    // Shader passes stack monotonically: 1 pass < 2 passes < 3 passes.
    let pass1 = img.get_pixel(70, 160).0; // world x = -90 (1 pass)
    let pass2 = img.get_pixel(140, 160).0; // world x = -20 (2 passes)
    let pass3 = img.get_pixel(230, 160).0; // world x = +70 (3 passes)
    assert!(
        pass1[3] > 40 && pass2[3] > pass1[3] + 25 && pass3[3] > pass2[3] + 15,
        "expected monotonic shader stacking: pass1={pass1:?}, pass2={pass2:?}, pass3={pass3:?}"
    );
    // Paper Pro teal hue preserved on shader.
    assert!(pass1[2] > pass1[0] + 100 && pass1[1] > pass1[0] + 80);

    // Black Fineliner crossing x = 0 (pixel x = 160) stays dark black OVER highlighter & shader.
    let crossing_hl = img.get_pixel(160, 60).0;
    let crossing_sh = img.get_pixel(160, 160).0;
    assert_eq!(crossing_hl, [0, 0, 0, 255]);
    assert_eq!(crossing_sh, [0, 0, 0, 255]);
}

#[test]
fn brush_fidelity_all_tools_single_point_and_eraser_clears_to_background() {
    let canvas = CanvasSize::new(300.0, 240.0, 100.0);
    let mut scene = Scene::default();

    // Ballpoint, Marker, Paper Pro RGBA Fineliner, default highlighter/shader (no extension),
    // single-point strokes, empty & NaN points, Eraser, EraserArea.
    scene.blocks.push(line_block(
        cid(1),
        cid(1),
        CrdtId::default(),
        CrdtId::default(),
        Line {
            tool: PenTool(2), // Ballpoint
            color: PenColor(0),
            thickness_scale: 2.0,
            points: vec![
                make_point(-100.0, 30.0, 0, 180, 20, 0),
                make_point(100.0, 30.0, 0, 220, 10, 0),
            ],
            ..Line::default()
        },
        Vec::new(),
    ));
    scene.blocks.push(line_block(
        cid(1),
        cid(2),
        cid(1),
        CrdtId::default(),
        Line {
            tool: PenTool(3), // Marker
            color: PenColor(6),
            thickness_scale: 2.0,
            points: vec![
                make_point(-100.0, 70.0, 40, 200, 15, 64),
                make_point(100.0, 70.0, 40, 200, 15, 64),
            ],
            ..Line::default()
        },
        Vec::new(),
    ));
    // Highlighter with PenColor(0) and no RGBA extension falls back to yellow.
    scene.blocks.push(line_block(
        cid(1),
        cid(3),
        cid(2),
        CrdtId::default(),
        Line {
            tool: PenTool(5),
            color: PenColor(0),
            thickness_scale: 1.0,
            points: vec![
                make_point(-100.0, 110.0, 0, 200, 0, 0),
                make_point(100.0, 110.0, 0, 200, 0, 0),
            ],
            ..Line::default()
        },
        Vec::new(),
    ));
    // Shader with no RGBA extension uses PenColor rgb.
    scene.blocks.push(line_block(
        cid(1),
        cid(4),
        cid(3),
        CrdtId::default(),
        Line {
            tool: PenTool(23),
            color: PenColor(7),
            thickness_scale: 1.0,
            points: vec![make_point(-60.0, 150.0, 0, 200, 0, 0)],
            ..Line::default()
        },
        Vec::new(),
    ));
    // Thick block with Paper Pro custom BGRA (PenColor::Highlight = 9) to be partially erased.
    scene.blocks.push(line_block(
        cid(1),
        cid(5),
        cid(4),
        CrdtId::default(),
        Line {
            tool: PenTool(4), // Fineliner with RGBA extension
            color: PenColor(9),
            thickness_scale: 2.0,
            points: vec![
                make_point(-100.0, 190.0, 160, 255, 0, 0),
                make_point(100.0, 190.0, 160, 255, 0, 0),
            ],
            ..Line::default()
        },
        paper_pro_rgba(10, 20, 30, 255),
    ));
    // Eraser stroke cutting vertically through x = -30.
    scene.blocks.push(line_block(
        cid(1),
        cid(6),
        cid(5),
        CrdtId::default(),
        Line {
            tool: PenTool(6), // Eraser
            color: PenColor(0),
            thickness_scale: 2.0,
            points: vec![
                make_point(-30.0, 160.0, 64, 255, 0, 0),
                make_point(-30.0, 220.0, 64, 255, 0, 0),
            ],
            ..Line::default()
        },
        Vec::new(),
    ));
    // Single-point eraser dot at x = 0, y = 190.
    scene.blocks.push(line_block(
        cid(1),
        cid(7),
        cid(6),
        CrdtId::default(),
        Line {
            tool: PenTool(6),
            color: PenColor(0),
            thickness_scale: 2.0,
            points: vec![make_point(0.0, 190.0, 64, 255, 0, 0)],
            ..Line::default()
        },
        Vec::new(),
    ));
    // EraserArea polygon clearing x in [30..70], y in [165..215].
    scene.blocks.push(line_block(
        cid(1),
        cid(8),
        cid(7),
        CrdtId::default(),
        Line {
            tool: PenTool(8), // EraserArea
            color: PenColor(0),
            thickness_scale: 1.0,
            points: vec![
                make_point(30.0, 165.0, 0, 0, 0, 0),
                make_point(70.0, 165.0, 0, 0, 0, 0),
                make_point(70.0, 215.0, 0, 0, 0, 0),
                make_point(30.0, 215.0, 0, 0, 0, 0),
            ],
            ..Line::default()
        },
        Vec::new(),
    ));
    // Empty and NaN-only lines must be safely ignored.
    scene.blocks.push(line_block(
        cid(1),
        cid(9),
        cid(8),
        CrdtId::default(),
        Line {
            tool: PenTool(1),
            points: Vec::new(),
            ..Line::default()
        },
        Vec::new(),
    ));
    scene.blocks.push(line_block(
        cid(1),
        cid(10),
        cid(9),
        CrdtId::default(),
        Line {
            tool: PenTool(1),
            points: vec![make_point(f32::NAN, 10.0, 20, 200, 0, 0)],
            ..Line::default()
        },
        Vec::new(),
    ));

    // On Transparent background, erased regions become exact [0, 0, 0, 0].
    let transparent = decode_png(
        &render_scene_to_png(
            &scene,
            &RenderOptions::default()
                .with_canvas(canvas)
                .with_background(Background::Transparent),
        )
        .unwrap(),
    );
    // Un-erased portion of the fineliner band at world x = -80 (px 70, 190) has RGBA [10, 20, 30, 255].
    assert_eq!(transparent.get_pixel(70, 190).0, [10, 20, 30, 255]);
    // Erased by Eraser stroke at world x = -30 (px 120, 190) -> transparent!
    assert_eq!(transparent.get_pixel(120, 190).0, [0, 0, 0, 0]);
    // Erased by single-point Eraser at world x = 0 (px 150, 190) -> transparent!
    assert_eq!(transparent.get_pixel(150, 190).0, [0, 0, 0, 0]);
    // Erased by EraserArea polygon at world x = 50 (px 200, 190) -> transparent!
    assert_eq!(transparent.get_pixel(200, 190).0, [0, 0, 0, 0]);

    // On Paper background, erased regions reveal Paper [247, 245, 240, 255].
    let paper = decode_png(
        &render_scene_to_png(
            &scene,
            &RenderOptions::default()
                .with_canvas(canvas)
                .with_background(Background::Paper),
        )
        .unwrap(),
    );
    assert_eq!(paper.get_pixel(120, 190).0, Background::Paper.rgba());
    assert_eq!(paper.get_pixel(200, 190).0, Background::Paper.rgba());
}

#[test]
fn opaque_bgra_requires_highlight_pen_color_and_zero_width_shader_tip_tapers() {
    let canvas = CanvasSize::new(320.0, 240.0, 100.0);
    let mut scene = Scene::default();
    let amber = paper_pro_rgba(238, 168, 78, 254);

    // PenColor(9) + BGRA on Paintbrush renders custom Amber.
    scene.blocks.push(line_block(
        cid(1),
        cid(1),
        CrdtId::default(),
        CrdtId::default(),
        Line {
            tool: PenTool(12),
            color: PenColor(9),
            thickness_scale: 2.0,
            points: vec![
                make_point(-100.0, 50.0, 64, 240, 10, 0),
                make_point(100.0, 50.0, 64, 240, 10, 0),
            ],
            ..Line::default()
        },
        amber.clone(),
    ));
    // PenColor(0) + BGRA on Paintbrush ignores BGRA and renders Black (matching Paper Pro hardware).
    scene.blocks.push(line_block(
        cid(1),
        cid(2),
        cid(1),
        CrdtId::default(),
        Line {
            tool: PenTool(12),
            color: PenColor(0),
            thickness_scale: 2.0,
            points: vec![
                make_point(-100.0, 110.0, 64, 240, 10, 0),
                make_point(100.0, 110.0, 64, 240, 10, 0),
            ],
            ..Line::default()
        },
        amber.clone(),
    ));
    // Variable-width Shader ending at width = 0 must taper cleanly instead of snapping to default_w.
    scene.blocks.push(line_block(
        cid(1),
        cid(3),
        cid(2),
        CrdtId::default(),
        Line {
            tool: PenTool(23),
            color: PenColor(9),
            thickness_scale: 2.0,
            points: vec![
                make_point(-100.0, 180.0, 16, 80, 10, 0),
                make_point(0.0, 180.0, 160, 240, 10, 0),
                make_point(100.0, 180.0, 0, 40, 10, 0),
            ],
            ..Line::default()
        },
        amber,
    ));

    let img = decode_png(
        &render_scene_to_png(
            &scene,
            &RenderOptions::default()
                .with_canvas(canvas)
                .with_background(Background::White),
        )
        .unwrap(),
    );
    let amber_px = img.get_pixel(160, 50).0;
    assert!(
        amber_px[0] > 210 && amber_px[1] > 140 && amber_px[2] < 120,
        "PenColor(9) + BGRA must render Amber, got {amber_px:?}"
    );
    let black_px = img.get_pixel(160, 110).0;
    assert!(
        black_px[0] < 40 && black_px[1] < 40 && black_px[2] < 40,
        "PenColor(0) + BGRA must ignore BGRA and render Black, got {black_px:?}"
    );
    // 18 px above the tapered right tip (x=260, y=162) must stay pure white (no 96px end-cap dot!).
    assert_eq!(
        img.get_pixel(260, 162).0,
        [255, 255, 255, 255],
        "zero-width shader endpoint must not snap to default_w circle"
    );
}

#[test]
fn invalid_options_and_malformed_rm_return_typed_errors() {
    let default = RenderOptions::default();

    assert!(matches!(
        render_rm_to_png(b"not a valid rm file".as_slice(), &default),
        Err(Error::Strokes(_))
    ));

    for bad_canvas in [
        CanvasSize::new(0.0, 100.0, 100.0),
        CanvasSize::new(100.0, -1.0, 100.0),
        CanvasSize::new(100.0, 100.0, 0.0),
        CanvasSize::new(f64::NAN, 100.0, 100.0),
    ] {
        assert!(matches!(
            render_rm_to_png(&[][..], &default.clone().with_canvas(bad_canvas)),
            Err(Error::Dimensions)
        ));
    }

    for bad_dpi in [0.0, -72.0, f64::NAN, f64::INFINITY, 1e9] {
        assert!(matches!(
            render_rm_to_png(&[][..], &default.clone().with_dpi(bad_dpi)),
            Err(Error::Dimensions)
        ));
    }

    for (w, h) in [(0, 100), (100, 0), (u32::MAX, 2)] {
        assert!(matches!(
            render_rm_to_png(&[][..], &default.clone().with_output_size(w, h)),
            Err(Error::Dimensions)
        ));
    }

    for bad_zoom in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            render_rm_to_png(&[][..], &default.clone().with_zoom(bad_zoom)),
            Err(Error::InvalidOption(_))
        ));
    }

    for bad_crop in [
        CropRegion::Coordinates {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 100.0,
        },
        CropRegion::Coordinates {
            x: f64::NAN,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        },
        CropRegion::Normalized {
            x: -0.1,
            y: 0.0,
            width: 0.5,
            height: 0.5,
        },
        CropRegion::Normalized {
            x: 0.6,
            y: 0.0,
            width: 0.5,
            height: 0.5,
        },
        CropRegion::Normalized {
            x: 0.0,
            y: 0.0,
            width: 0.5,
            height: 0.0,
        },
    ] {
        assert!(matches!(
            render_rm_to_png(&[][..], &default.clone().with_crop(bad_crop)),
            Err(Error::InvalidOption(_))
        ));
    }

    for bad_spacing in [0.0, -50.0, f64::NAN] {
        assert!(matches!(
            render_rm_to_png(
                &[][..],
                &default.clone().with_grid(GridOverlay {
                    spacing: bad_spacing,
                    ..GridOverlay::default()
                })
            ),
            Err(Error::InvalidOption(_))
        ));
    }

    for bad_margin in [
        MarginOverlay::uniform(-1.0),
        MarginOverlay::uniform(f64::NAN),
        MarginOverlay {
            top: 0.0,
            right: 702.0,
            bottom: 0.0,
            left: 702.0,
        },
        MarginOverlay {
            top: 1000.0,
            right: 0.0,
            bottom: 1000.0,
            left: 0.0,
        },
    ] {
        assert!(matches!(
            render_rm_to_png(&[][..], &default.clone().with_margins(bad_margin)),
            Err(Error::InvalidOption(_))
        ));
    }
}
