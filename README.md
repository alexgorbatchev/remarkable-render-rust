`remarkable-render` rasterizes native reMarkable `.rm` stroke scenes directly to PNG and inspects or composites PDFs for Rust applications that author, preview, or browse tablet documents.

| Standalone `.rm` portrait ([source](https://github.com/alexgorbatchev/remarkable-ink-rust/blob/main/examples/mona-lisa.jpg)) | Declarative engraving ([JSON](https://github.com/alexgorbatchev/remarkable-ink-rust/blob/main/examples/celestial-astrolabe.json)) | Calibrated brush & BGRA probe | Coordinate grid & margin overlays |
| :---: | :---: | :---: | :---: |
| ![8,757-stroke Mona Lisa native .rm portrait rendered offline without PDFium](docs/assets/mona-lisa.png) | ![Multi-layer celestial astrolabe and compass rose rendered from native .rm strokes](docs/assets/celestial-astrolabe.png) | ![Paper Pro BGRA gating, opaque SourceOver crossings, variable taper, and Multiply shader probe](docs/assets/brush-fidelity-probe.png) | ![Calibration swatch rendered with center-origin coordinate grid and safe-margin overlays](docs/assets/calibration-swatch-grid.png) |

# What It Does

- **Standalone `.rm` PNG rendering**: Rasterizes raw v6 `.rm` bytes or parsed `rmscene::Scene` values directly to RGBA PNGs without a PDF background, with device presets (`Remarkable2`, `PaperPro`, `PaperProMove`) in portrait or landscape and paper, white, transparent, or custom backgrounds.
- **Visual inspection overlays**: Adds optional coordinate grids (center-origin X and top-origin Y ticks), page margin guides, layer visibility or name filtering, and coordinate-space or normalized crop and zoom regions.
- **Calibrated brush rendering**: Models pencil opacity and paper-tooth grain, calligraphy nib-angle and pressure modulation, paintbrush pressure/width/intensity curves, eraser clearing, and translucent highlighter/shader stacking with Paper Pro RGBA extensions.
- **PDF inspection (`pdf` feature)**: Opens bytes, paths, or readers and extracts page text, raw link annotations, dated planner indexes, and PDF-plus-handwriting page previews.

# How It Works

1. Pass `.rm` bytes or a parsed `rmscene::Scene` and a `RenderOptions` configuration to `render_rm_to_png` or `render_scene_to_png` to produce a standalone RGBA PNG.
2. With the default `pdf` feature enabled, open a PDF as a `Document`, read page text and links, index dated planner headers for a supplied year, or composite strokes over a rendered PDF page with `render_planner_page`.

# How it Really Works

- Calls block until their work finishes. Standalone `.rm` rendering runs entirely in memory in pure Rust with no external libraries, font files, or network requests.
- Standalone `.rm` coordinates place `x = 0` at the horizontal center of the page (`[-width / 2, width / 2]`) and `y = 0` at the top edge (`[0, height]`). Device presets use native hardware dimensions and DPI: reMarkable 2 (`1404 x 1872` at `226` DPI), Paper Pro (`1620 x 2160` at `229` DPI), and Paper Pro Move (`954 x 1696` at `264` DPI).
- Within each selected layer, highlighters and shaders render beneath pen ink with subtractive `Multiply` compositing so separate translucent passes stack realistically while a single continuous stroke stays flat, opaque pens (`paintbrush`, `marker`, `calligraphy`, `pencil`, `mechanical-pencil`, `ballpoint`, `fineliner`) composite with `SourceOver` and apply `[0x84, 0x01, B, G, R, A]` custom BGRA overrides only when `line.color` is `PenColor::Highlight` (`9`), and erasers clear ink to reveal the selected background (including alpha `0` on `Background::Transparent`). By default, `LayerFilter::Visible` skips hidden layers and tombstones; `LayerFilter::Names` isolates matching layers (and nested subgroups) even when marked hidden.
- With the default `pdf` feature enabled, documents own their PDF bytes until dropped, borrowed documents stay open after indexing or rendering, and PDF calls serialize across threads. The first PDF operation loads a pinned native PDFium 8066 library, downloading and SHA-256 verifying it into `$XDG_CACHE_HOME/pdfium-bundled/pdfium-8066/` (or `~/.cache/pdfium-bundled/pdfium-8066/`) when absent. PDFium remains loaded for the process lifetime; use this package as the process's sole PDFium runtime owner.
- Page indexes start at zero. Link rectangles use default PDF user-space coordinates, with y increasing upwards; crop-box origins and page rotation are not applied. URI actions remain raw `Vec<u8>` data, including invalid UTF-8. A catalog URI base is concatenated according to PDFium's rules, without URL normalization. A URI resembling `#page=2` remains external unless the annotation has an internal destination.
- Text comes from the PDF text layer. Link text includes characters overlapping the rectangle and collapses whitespace. Handwriting and images are not OCR inputs.
- Planner headers begin with an English abbreviated month and day number and contain a full English weekday. `Notes` identifies the day view; `Day` identifies the notes view. The supplied year determines calendar validity. The weekday label is not cross-checked against that date, and the last matching page wins. Invalid dates, unrecognized headers, and unreadable pages are skipped.
- PDF rendering uses `ceil(points × DPI / 72)` dimensions; non-positive DPI selects `200`. PDF annotations are omitted, output is an RGBA PNG preview rather than an editable tablet document, and invalid inputs return typed `Error` variants.

# Prerequisites

- Standalone `.rm` rendering (`default-features = false`) has no external runtime prerequisites.
- The default `pdf` feature requires a supported native PDFium target (Linux or macOS on x86-64 or ARM64, or Windows on x86, x86-64, or ARM64) and network access for the initial library download unless a pinned copy is already cached or selected via `PDFIUM_LIB_PATH`.

# Installation

With default features (standalone `.rm` rendering plus PDFium support):

```sh
cargo add remarkable-render --git https://github.com/alexgorbatchev/remarkable-render-rust.git
```

Without PDF/PDFium dependencies (pure-Rust standalone `.rm` rendering only):

```sh
cargo add remarkable-render --git https://github.com/alexgorbatchev/remarkable-render-rust.git --no-default-features
```

# Quick Start

Standalone `.rm` rendering (works with or without the `pdf` feature):

```rust
use remarkable_render::{
    Background, DeviceProfile, GridOverlay, MarginOverlay, Orientation, RenderOptions,
    render_rm_to_png,
};

fn main() -> remarkable_render::Result<()> {
    let rm = include_bytes!("tests/fixtures/sample.rm").as_slice();
    let options = RenderOptions::for_device(DeviceProfile::PaperPro, Orientation::Portrait)
        .with_dpi(114.5)
        .with_background(Background::Paper)
        .with_grid(GridOverlay::default())
        .with_margins(MarginOverlay::default());
    let png = render_rm_to_png(rm, &options)?;
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    Ok(())
}
```

PDF inspection and planner compositing (requires the default `pdf` feature):

```rust
use remarkable_render::{Document, index_planner_dates, render_planner_page};

fn main() -> remarkable_render::Result<()> {
    let pdf = include_bytes!("tests/fixtures/planner.pdf").as_slice();
    let document = Document::from_bytes(pdf)?;
    assert_eq!(document.num_pages(), 19);
    assert!(document.text(0)?.contains("Jan 1"));
    let dates = index_planner_dates(&document, 2026)?;
    assert!(dates.contains_key("2026-01-01"));
    let png = render_planner_page(&document, 0, &[], 72)?;
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    Ok(())
}
```

# API

| Entry point | Result | Feature | Purpose |
| :--- | :--- | :--- | :--- |
| `render_rm_to_png(source, options)` | `Result<Vec<u8>>` | Always | Rasterizes `.rm` bytes or `rmscene::Scene` directly to an RGBA PNG. |
| `render_scene_to_png(scene, options)` | `Result<Vec<u8>>` | Always | Rasterizes a parsed `rmscene::Scene` directly to an RGBA PNG. |
| `RenderOptions`, `DeviceProfile`, `Orientation`, `CanvasSize` | Config types | Always | Selects device presets, orientation, explicit canvas size, DPI, output pixels, and zoom. |
| `Background`, `GridOverlay`, `MarginOverlay`, `LayerFilter`, `CropRegion` | Config types | Always | Configures paper/white/transparent/RGBA backgrounds, coordinate grids, margins, layer filters, and crops. |
| `Document::from_bytes`, `from_path`, `from_reader` | `Result<Document>` | `pdf` | Opens and owns a PDF. |
| `Document::num_pages()` | `usize` | `pdf` | Returns the page count. |
| `Document::text(page)` | `Result<String>` | `pdf` | Extracts the PDF text layer. |
| `Document::links(page)` | `Result<Vec<PageLink>>` | `pdf` | Enumerates links, their destinations, raw URIs, rectangles, and labels. |
| `index_planner_dates(source, year)` | `Result<PlannerIndex>` | `pdf` | Maps date strings to `PlannerKind::Day` and `PlannerKind::Notes` page indexes. |
| `render_planner_page(source, page, strokes, dpi)` | `Result<Vec<u8>>` | `pdf` | Produces an RGBA PNG compositing strokes over a PDF page. |

`SceneSource` accepts `&[u8]`, `&Vec<u8>`, or `&rmscene::Scene` through `From`. `DocumentSource` accepts a borrowed document, byte slice, byte vector, path, or string path through `From`, plus `DocumentSource::Reader(&mut reader)`. `Error` distinguishes I/O, dimensions, invalid options, strokes, PNG encoding, and (`pdf` feature) native initialization, digest verification, PDF operations, page bounds, year, and SVG errors.

# Configuration

Set PDFium environment variables before the first PDF operation when using the `pdf` feature; the runtime retains its initial library selection.

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| `PDFIUM_LIB_PATH` | Platform cache/download | Selects an existing library file. Its bytes must match the platform's pinned PDFium 8066 digest. A missing file falls back to cache/download. |
| `PDFIUM_BUNDLED_CACHE_DIR` | `$XDG_CACHE_HOME/pdfium-bundled` or `~/.cache/pdfium-bundled` | Selects the cache root; `pdfium-8066` is appended. |
| `PDFIUM_NO_AUTO_DOWNLOAD` | Unset | Presence disables downloads; an intact cache or explicit library remains usable. |

# Compatibility

PDF inspection and planner compositing derive from [go-remarkable-render](https://github.com/alexgorbatchev/go-remarkable-render). Rust ownership closes handles automatically, internal destinations use `Option<usize>`, and URI bytes avoid UTF-8 coercion. Planner indexing rejects February 30/31, April 31, and February 29 in non-leap years. Rasterizer and alpha quantization differences mean previews are not byte-identical across implementations. Stroke-format decoding follows the [rmscene](https://github.com/alexgorbatchev/rmscene-rust) dependency.

# License

[MIT](./LICENSE), copyright 2026 Alex Gorbatchev.
