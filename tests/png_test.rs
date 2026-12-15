//! PNG export: decoded output, scales, backgrounds, and the limits that refuse a raster
//! before allocating it.

#![cfg(feature = "png")]

use nsh_mermaid::{MermaidTheme, PngError, RenderOptions, render_mermaid_uncached};

fn render(source: &str, transparent: bool) -> nsh_mermaid::RenderedDiagram {
    let options = RenderOptions::with_theme(MermaidTheme::ZincLight).transparent(transparent);
    render_mermaid_uncached(source, &options).expect("diagram renders")
}

struct Decoded {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Decoded {
    fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let offset = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[offset],
            self.rgba[offset + 1],
            self.rgba[offset + 2],
            self.rgba[offset + 3],
        ]
    }
}

fn decode(bytes: &[u8]) -> Decoded {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG header");
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).expect("valid PNG data");
    rgba.truncate(info.buffer_size());
    assert_eq!(
        info.color_type,
        png::ColorType::Rgba,
        "PNG export keeps an alpha channel"
    );
    Decoded {
        width: info.width,
        height: info.height,
        rgba,
    }
}

#[test]
fn a_transparent_diagram_keeps_transparent_corners() {
    let diagram = render("flowchart LR\n  A[Start] --> B[Done]", true);
    let png = diagram.to_png(1.0).expect("PNG is produced");
    let decoded = decode(&png);

    assert_eq!(decoded.width, diagram.width.ceil() as u32);
    assert_eq!(decoded.height, diagram.height.ceil() as u32);
    assert_eq!(decoded.pixel(0, 0)[3], 0, "the corner stays transparent");

    let drawn = (0..decoded.height)
        .flat_map(|y| (0..decoded.width).map(move |x| (x, y)))
        .filter(|&(x, y)| decoded.pixel(x, y)[3] > 0)
        .count();
    assert!(drawn > 0, "the diagram itself is drawn");
}

#[test]
fn an_opaque_diagram_fills_its_canvas() {
    let diagram = render("flowchart LR\n  A[Start] --> B[Done]", false);
    let png = diagram.to_png(1.0).expect("PNG is produced");
    let decoded = decode(&png);
    assert_eq!(decoded.pixel(0, 0)[3], 255, "the canvas is opaque");
}

#[test]
fn scale_multiplies_both_dimensions() {
    let diagram = render("flowchart LR\n  A[Start] --> B[Done]", true);
    for (scale, factor) in [(1.0, 1.0), (1.5, 1.5), (2.0, 2.0)] {
        let decoded = decode(&diagram.to_png(scale).expect("PNG is produced"));
        assert_eq!(decoded.width, (diagram.width * factor).ceil() as u32);
        assert_eq!(decoded.height, (diagram.height * factor).ceil() as u32);
    }
}

#[test]
fn scales_are_validated() {
    let diagram = render("flowchart LR\n  A --> B", true);
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            diagram.to_png(scale),
            Err(PngError::InvalidScale),
            "scale {scale} must be refused"
        );
    }
}

#[test]
fn chinese_labels_produce_a_non_empty_raster() {
    // Automatic check: the raster is produced and has content. Whether the glyphs are the
    // right ones is a font question — see the manual comparison note in docs/compatibility.md.
    let diagram = render("flowchart LR\n  开始 --> 结束", true);
    let png = diagram.to_png(2.0).expect("PNG is produced");
    let decoded = decode(&png);
    let drawn = (0..decoded.height)
        .flat_map(|y| (0..decoded.width).map(move |x| (x, y)))
        .filter(|&(x, y)| decoded.pixel(x, y)[3] > 0)
        .count();
    assert!(
        drawn > (decoded.width * decoded.height / 100) as usize,
        "text and shapes cover more than a stray pixel"
    );
}

/// The glyphs themselves, not just "some pixels were drawn": two labels of the same width
/// and the same layout must differ where the characters differ. A host with no CJK font draws
/// every one of them with the same fallback box, so the two rasters would be identical.
#[test]
fn chinese_glyphs_are_actually_drawn() {
    let first = render("flowchart LR\n  A[开始] --> B[完成]", true);
    let second = render("flowchart LR\n  A[甲乙] --> B[完成]", true);
    assert_eq!(
        (first.width, first.height),
        (second.width, second.height),
        "the two sources must keep the same layout for the comparison to mean anything"
    );

    let first = decode(&first.to_png(2.0).expect("PNG is produced"));
    let second = decode(&second.to_png(2.0).expect("PNG is produced"));
    assert_eq!((first.width, first.height), (second.width, second.height));

    let differing = (0..first.height)
        .flat_map(|y| (0..first.width).map(move |x| (x, y)))
        .filter(|&(x, y)| first.pixel(x, y) != second.pixel(x, y))
        .count();
    assert!(
        differing > (first.width * first.height / 1000) as usize,
        "different characters must draw differently ({differing} pixels)"
    );
}
