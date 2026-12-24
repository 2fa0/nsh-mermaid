//! Mermaid `%%{init: ...}%%` directive serialization and YAML frontmatter-safe injection.

use std::fmt::{Display, Write as _};

use crate::options::{EdgeCurve, RenderOptions};
use crate::preprocess::frontmatter_end_offset;

use super::color::{categorical_hexes, mix_hex};
use super::{MermaidTheme, ResolvedPalette};

const DEFAULT_FONT_FAMILY: &str = "Inter, -apple-system, BlinkMacSystemFont, PingFang SC, Hiragino Sans GB, Microsoft YaHei, Noto Sans CJK SC, WenQuanYi Micro Hei, sans-serif";

/// Lightweight JSON object writer that appends directly into a single `String`
/// buffer, avoiding hundreds of intermediate `format!()` / `Vec<String>` allocations.
struct JsonObjBuf<'a> {
    out: &'a mut String,
    has_fields: bool,
}

impl<'a> JsonObjBuf<'a> {
    fn new(out: &'a mut String) -> Self {
        out.push('{');
        Self {
            out,
            has_fields: false,
        }
    }

    fn sep(&mut self) {
        if self.has_fields {
            self.out.push_str(", ");
        }
        self.has_fields = true;
    }

    fn key(&mut self, key: &str) {
        self.sep();
        self.out.push('"');
        self.out.push_str(key);
        self.out.push_str("\": ");
    }

    fn key_indexed(&mut self, prefix: &str, index: usize) {
        self.sep();
        let _ = write!(self.out, "\"{prefix}{index}\": ");
    }

    fn str_field(&mut self, key: &str, value: &str) {
        self.key(key);
        push_quoted_json(self.out, value);
    }

    fn str_indexed(&mut self, prefix: &str, index: usize, value: &str) {
        self.key_indexed(prefix, index);
        push_quoted_json(self.out, value);
    }

    fn raw_field(&mut self, key: &str, value: impl Display) {
        self.key(key);
        let _ = write!(self.out, "{value}");
    }

    fn str_array_field(&mut self, key: &str, values: &[String]) {
        self.key(key);
        self.out.push('[');
        for (i, value) in values.iter().enumerate() {
            if i > 0 {
                self.out.push_str(", ");
            }
            push_quoted_json(self.out, value);
        }
        self.out.push(']');
    }

    fn nested_object(&mut self, key: &str, f: impl FnOnce(&mut JsonObjBuf<'_>)) {
        self.key(key);
        let mut child = JsonObjBuf::new(self.out);
        f(&mut child);
        child.finish();
    }

    fn finish(self) {
        self.out.push('}');
    }
}

fn push_quoted_json(out: &mut String, input: &str) {
    out.push('"');
    push_escaped_json_str(out, input);
    out.push('"');
}

fn push_escaped_json_str(out: &mut String, input: &str) {
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < '\u{20}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
}

/// Serializes a [`ResolvedPalette`] and optional layout spacing into a Mermaid `%%{init: ...}%%`
/// directive using `theme: "base"` and concrete `themeVariables` for every diagram family.
pub fn palette_to_init_directive(
    palette: &ResolvedPalette,
    font: Option<&str>,
    node_spacing: Option<f32>,
    layer_spacing: Option<f32>,
) -> String {
    let config = palette_config_json(palette, font, node_spacing, layer_spacing, None);
    format!("%%{{init: {config}}}%%")
}

fn palette_config_json(
    palette: &ResolvedPalette,
    font: Option<&str>,
    node_spacing: Option<f32>,
    layer_spacing: Option<f32>,
    curve: Option<EdgeCurve>,
) -> String {
    let categorical = categorical_hexes(&palette.accent, &palette.bg, 12);
    let cat = |index: usize| categorical[index % categorical.len()].as_str();
    let plot_palette = categorical.join(",");
    let subtle = |weight: f32| mix_hex(&palette.fg, &palette.bg, weight);

    let mut out = String::with_capacity(4096);

    let mut top = JsonObjBuf::new(&mut out);
    top.str_field("theme", "base");

    let valid_ns = node_spacing.filter(|v| v.is_finite() && *v > 0.0);
    let valid_ls = layer_spacing.filter(|v| v.is_finite() && *v > 0.0);
    if valid_ns.is_some() || valid_ls.is_some() || curve.is_some() {
        top.nested_object("flowchart", |fc| {
            if let Some(ns) = valid_ns {
                fc.raw_field("nodeSpacing", ns);
            }
            if let Some(ls) = valid_ls {
                fc.raw_field("rankSpacing", ls);
            }
            if let Some(c) = curve {
                fc.str_field("curve", c.as_str());
            }
        });
    }

    // Journey colors live in Mermaid's `journey` config, not `themeVariables`.
    top.nested_object("journey", |j| {
        j.str_array_field("actorColours", &categorical[0..6]);
        j.str_array_field("sectionFills", &categorical[0..7]);
        j.str_array_field("sectionColours", std::slice::from_ref(&palette.bg));
    });

    // C4 element paints are config colors, not themeVariables.
    let c4_person = mix_hex(&palette.accent, "#0b1020", 0.8);
    let c4_system = mix_hex(&palette.accent, "#0b1020", 0.62);
    let c4_container = mix_hex(&palette.accent, "#0b1020", 0.55);
    let c4_component = mix_hex(&palette.accent, "#0b1020", 0.45);
    let c4_external = mix_hex(&palette.fg, "#0b1020", 0.55);
    let c4_external_border = mix_hex(&palette.fg, "#0b1020", 0.7);

    top.nested_object("c4", |c4| {
        for (prefix, fill, border) in [
            ("person", c4_person.as_str(), palette.accent.as_str()),
            (
                "external_person",
                c4_external.as_str(),
                c4_external_border.as_str(),
            ),
            ("system", c4_system.as_str(), c4_container.as_str()),
            ("system_db", c4_system.as_str(), c4_container.as_str()),
            ("system_queue", c4_system.as_str(), c4_container.as_str()),
            (
                "external_system",
                c4_external.as_str(),
                c4_external_border.as_str(),
            ),
            (
                "external_system_db",
                c4_external.as_str(),
                c4_external_border.as_str(),
            ),
            (
                "external_system_queue",
                c4_external.as_str(),
                c4_external_border.as_str(),
            ),
            ("container", c4_container.as_str(), c4_component.as_str()),
            ("container_db", c4_container.as_str(), c4_component.as_str()),
            (
                "container_queue",
                c4_container.as_str(),
                c4_component.as_str(),
            ),
            (
                "external_container",
                c4_external.as_str(),
                c4_external_border.as_str(),
            ),
            (
                "external_container_db",
                c4_external.as_str(),
                c4_external_border.as_str(),
            ),
            (
                "external_container_queue",
                c4_external.as_str(),
                c4_external_border.as_str(),
            ),
            ("component", c4_component.as_str(), palette.border.as_str()),
            (
                "component_db",
                c4_component.as_str(),
                palette.border.as_str(),
            ),
            (
                "component_queue",
                c4_component.as_str(),
                palette.border.as_str(),
            ),
            (
                "external_component",
                c4_external.as_str(),
                c4_external_border.as_str(),
            ),
            (
                "external_component_db",
                c4_external.as_str(),
                c4_external_border.as_str(),
            ),
            (
                "external_component_queue",
                c4_external.as_str(),
                c4_external_border.as_str(),
            ),
        ] {
            c4.sep();
            let _ = write!(c4.out, "\"{prefix}_bg_color\": ");
            push_quoted_json(c4.out, fill);
            c4.sep();
            let _ = write!(c4.out, "\"{prefix}_border_color\": ");
            push_quoted_json(c4.out, border);
        }
    });

    top.nested_object("themeVariables", |vars| {
        vars.raw_field("darkMode", palette.dark_mode);
        vars.str_field("background", &palette.bg);
        vars.str_field("fontFamily", font.unwrap_or(DEFAULT_FONT_FAMILY));

        // Generic nodes, clusters, links, and text.
        vars.str_field("primaryColor", &palette.surface);
        vars.str_field("primaryTextColor", &palette.fg);
        vars.str_field("primaryBorderColor", &palette.border);
        vars.str_field("secondaryColor", &palette.group_header);
        vars.str_field("secondaryTextColor", &palette.text_sec);
        vars.str_field("secondaryBorderColor", &palette.inner_stroke);
        vars.str_field("tertiaryColor", &palette.bg);
        vars.str_field("tertiaryTextColor", &palette.text_muted);
        vars.str_field("tertiaryBorderColor", &palette.inner_stroke);
        vars.str_field("lineColor", &palette.line);
        vars.str_field("textColor", &palette.fg);
        vars.str_field("mainBkg", &palette.surface);
        vars.str_field("nodeBkg", &palette.surface);
        vars.str_field("nodeBorder", &palette.border);
        vars.str_field("nodeTextColor", &palette.fg);
        vars.str_field("clusterBkg", &palette.group_header);
        vars.str_field("clusterBorder", &palette.inner_stroke);
        vars.str_field("defaultLinkColor", &palette.line);
        vars.str_field("arrowheadColor", &palette.accent);
        vars.str_field("titleColor", &palette.fg);
        vars.str_field("edgeLabelBackground", &palette.bg);

        // Mermaid class scales feed pie, journey, timeline, git, and quadrant theming.
        for index in 0..12 {
            vars.str_indexed("cScale", index, cat(index));
            vars.str_indexed("cScaleLabel", index, &palette.bg);
            vars.str_indexed("cScaleInv", index, &palette.bg);
        }

        // Pie charts must not collapse into near-identical grays.
        for index in 0..12 {
            vars.str_indexed("pie", index + 1, cat(index));
        }
        vars.str_field("pieSectionTextColor", &palette.bg);
        vars.str_field("pieLegendTextColor", &palette.fg);
        vars.str_field("pieTitleTextColor", &palette.fg);
        vars.str_field("pieStrokeColor", &palette.bg);
        vars.str_field("pieOuterStrokeColor", &palette.border);
        vars.raw_field("pieOpacity", "0.95");

        // Git graph branches.
        for index in 0..8 {
            vars.str_indexed("git", index, cat(index));
            vars.str_indexed("gitBranchLabel", index, &palette.bg);
            vars.str_indexed("gitInv", index, &palette.bg);
        }
        vars.str_field("branchLabelColor", &palette.bg);
        vars.str_field("commitLabelBackground", &palette.group_header);
        vars.str_field("commitLabelColor", &palette.fg);

        // Sequence diagrams.
        vars.str_field("actorBkg", &palette.surface);
        vars.str_field("actorBorder", &palette.border);
        vars.str_field("actorTextColor", &palette.fg);
        vars.str_field("actorLineColor", &palette.line);
        vars.str_field("signalColor", &palette.accent);
        vars.str_field("signalTextColor", &palette.fg);
        vars.str_field("labelBoxBkgColor", &palette.surface);
        vars.str_field("labelBoxBorderColor", &palette.border);
        vars.str_field("labelTextColor", &palette.fg);
        vars.str_field("loopTextColor", &palette.text_sec);
        vars.str_field("noteBkgColor", &palette.group_header);
        vars.str_field("noteBorderColor", &palette.border);
        vars.str_field("noteTextColor", &palette.text_sec);
        vars.str_field("activationBkgColor", &palette.group_header);
        vars.str_field("activationBorderColor", &palette.accent);
        vars.str_field("sequenceNumberColor", &palette.bg);

        // ER attributes.
        vars.str_field("attributeBackgroundColorOdd", &palette.surface);
        vars.str_field("attributeBackgroundColorEven", &palette.group_header);

        // Gantt and journey task fills.
        for index in 0..8 {
            vars.str_indexed("fillType", index, cat(index));
        }
        let critical = mix_hex("#e11d48", &palette.bg, 0.8);
        let critical_border = mix_hex("#be123c", &palette.bg, 0.9);
        vars.str_field("sectionBkgColor", &palette.group_header);
        vars.str_field("sectionBkgColor2", &subtle(0.08));
        vars.str_field("altSectionBkgColor", &subtle(0.04));
        vars.str_field("taskBkgColor", &palette.surface);
        vars.str_field("taskBorderColor", &palette.border);
        vars.str_field("taskTextColor", &palette.fg);
        vars.str_field("taskTextOutsideColor", &palette.fg);
        vars.str_field("taskTextDarkColor", &palette.bg);
        vars.str_field("taskTextLightColor", &palette.fg);
        vars.str_field("taskTextClickableColor", &palette.accent);
        vars.str_field("activeTaskBkgColor", &palette.accent);
        vars.str_field("activeTaskBorderColor", &palette.accent);
        vars.str_field(
            "doneTaskBkgColor",
            &mix_hex(&palette.accent, &palette.bg, 0.55),
        );
        vars.str_field(
            "doneTaskBorderColor",
            &mix_hex(&palette.accent, &palette.bg, 0.8),
        );
        vars.str_field("critBkgColor", &critical);
        vars.str_field("critBorderColor", &critical_border);
        vars.str_field("todayLineColor", &palette.accent);
        vars.str_field("vertLineColor", &palette.inner_stroke);
        vars.str_field("gridColor", &palette.inner_stroke);

        // Quadrant chart backgrounds, points, and borders.
        vars.str_field("quadrant1Fill", &subtle(0.04));
        vars.str_field("quadrant2Fill", &subtle(0.06));
        vars.str_field("quadrant3Fill", &subtle(0.09));
        vars.str_field("quadrant4Fill", &subtle(0.12));
        for index in 1..=4 {
            vars.sep();
            let _ = write!(vars.out, "\"quadrant{index}TextFill\": ");
            push_quoted_json(vars.out, &palette.fg);
        }
        vars.str_field("quadrantPointFill", &palette.accent);
        vars.str_field("quadrantPointTextFill", &palette.fg);
        vars.str_field("quadrantXAxisTextFill", &palette.fg);
        vars.str_field("quadrantYAxisTextFill", &palette.fg);
        vars.str_field("quadrantTitleFill", &palette.fg);
        vars.str_field("quadrantInternalBorderStrokeFill", &palette.inner_stroke);
        vars.str_field("quadrantExternalBorderStrokeFill", &palette.border);

        // XY chart axes and series palette.
        vars.nested_object("xyChart", |xy| {
            xy.str_field("backgroundColor", "transparent");
            xy.str_field("titleColor", &palette.fg);
            xy.str_field("dataLabelColor", &palette.fg);
            xy.str_field("legendTextColor", &palette.fg);
            xy.str_field("xAxisTitleColor", &palette.fg);
            xy.str_field("xAxisLabelColor", &palette.text_sec);
            xy.str_field("xAxisTickColor", &palette.line);
            xy.str_field("xAxisLineColor", &palette.line);
            xy.str_field("yAxisTitleColor", &palette.fg);
            xy.str_field("yAxisLabelColor", &palette.text_sec);
            xy.str_field("yAxisTickColor", &palette.line);
            xy.str_field("yAxisLineColor", &palette.line);
            xy.str_field("plotColorPalette", &plot_palette);
        });

        // Radar chart.
        vars.nested_object("radar", |radar| {
            radar.str_field("axisColor", &palette.line);
            radar.raw_field("axisStrokeWidth", 2);
            radar.raw_field("axisLabelFontSize", 12);
            radar.raw_field("curveOpacity", 0.45);
            radar.raw_field("curveStrokeWidth", 2);
            radar.str_field("graticuleColor", &palette.inner_stroke);
            radar.raw_field("graticuleStrokeWidth", 1);
            radar.raw_field("graticuleOpacity", 0.3);
            radar.raw_field("legendBoxSize", 12);
            radar.raw_field("legendFontSize", 12);
        });

        // States, classes, and composite states.
        vars.str_field("stateBkg", &palette.surface);
        vars.str_field("stateBorder", &palette.border);
        vars.str_field("stateLabelColor", &palette.fg);
        vars.str_field("labelBackgroundColor", &palette.surface);
        vars.str_field("compositeBackground", &palette.group_header);
        vars.str_field("compositeBorder", &palette.border);
        vars.str_field("compositeTitleBackground", &palette.group_header);
        vars.str_field("altBackground", &subtle(0.05));
        vars.str_field("innerEndBackground", &palette.border);
        vars.str_field("specialStateColor", &palette.accent);
        vars.str_field("transitionColor", &palette.line);
        vars.str_field("transitionLabelColor", &palette.fg);
        vars.str_field("classText", &palette.fg);
        vars.str_field("errorBkgColor", &palette.group_header);
        vars.str_field("errorTextColor", &palette.text_muted);

        // Requirements and architecture.
        vars.str_field("requirementBackground", &palette.surface);
        vars.str_field("requirementBorderColor", &palette.border);
        vars.raw_field("requirementBorderSize", 1);
        vars.str_field("requirementTextColor", &palette.fg);
        vars.str_field("relationColor", &palette.line);
        vars.str_field("relationLabelBackground", &palette.bg);
        vars.str_field("relationLabelColor", &palette.fg);
        vars.str_field("requirementEdgeLabelBackground", &palette.bg);
        vars.str_field("archEdgeColor", &palette.line);
        vars.str_field("archEdgeArrowColor", &palette.accent);
        vars.raw_field("archEdgeWidth", 2);
        vars.str_field("archGroupBorderColor", &palette.border);
        vars.raw_field("archGroupBorderWidth", 1);

        // C4 person shapes.
        vars.str_field("personBkg", &palette.surface);
        vars.str_field("personBorder", &palette.border);

        // Venn, tags, and commit labels.
        for index in 1..=8 {
            vars.str_indexed("venn", index, cat(index - 1));
        }
        vars.str_field("vennSetTextColor", &palette.fg);
        vars.str_field("vennTitleTextColor", &palette.fg);
        vars.str_field("tagLabelColor", &palette.fg);
        vars.str_field("tagLabelBackground", &palette.surface);
        vars.str_field("tagLabelBorder", &palette.border);
    });

    top.finish();
    out
}

/// Injects an `%%{init: ...}%%` theme directive into `source` (after YAML frontmatter if present),
/// leaving sources that already specify an init directive untouched.
pub fn inject_theme_directive(
    source: &str,
    options: &RenderOptions,
    palette: Option<&ResolvedPalette>,
) -> String {
    if has_init_directive(source) {
        return source.to_owned();
    }

    match render_config_json(options, palette) {
        Some(config) => insert_after_frontmatter(source, &format!("%%{{init: {config}}}%%")),
        None => source.to_owned(),
    }
}

pub(crate) fn render_config_json(
    options: &RenderOptions,
    palette: Option<&ResolvedPalette>,
) -> Option<String> {
    let valid_ns = options.node_spacing.filter(|v| v.is_finite() && *v > 0.0);
    let valid_ls = options.layer_spacing.filter(|v| v.is_finite() && *v > 0.0);
    let has_flowchart = valid_ns.is_some() || valid_ls.is_some() || options.curve.is_some();
    let effective_theme = options.theme.resolve(false);

    if let Some(palette) = palette {
        Some(palette_config_json(
            palette,
            options.font.as_deref(),
            options.node_spacing,
            options.layer_spacing,
            options.curve,
        ))
    } else if effective_theme == MermaidTheme::Default && options.font.is_none() && !has_flowchart {
        None
    } else {
        let mut out = String::with_capacity(128);
        let mut top = JsonObjBuf::new(&mut out);
        top.str_field("theme", effective_theme.as_str());
        if has_flowchart {
            top.nested_object("flowchart", |fc| {
                if let Some(ns) = valid_ns {
                    fc.raw_field("nodeSpacing", ns);
                }
                if let Some(ls) = valid_ls {
                    fc.raw_field("rankSpacing", ls);
                }
                if let Some(c) = options.curve {
                    fc.str_field("curve", c.as_str());
                }
            });
        }
        if let Some(f) = options.font.as_deref() {
            top.nested_object("themeVariables", |tv| {
                tv.str_field("fontFamily", f);
            });
        }
        top.finish();
        Some(out)
    }
}

fn has_init_directive(source: &str) -> bool {
    let bytes = source.as_bytes();
    let mut i = 0;
    while let Some(rel) = source[i..].find("%%{") {
        let after = source[i + rel + 3..].trim_start();
        if after
            .strip_prefix("init")
            .is_some_and(|rest| rest.trim_start().starts_with(':'))
        {
            return true;
        }
        i += rel + 3;
        if i >= bytes.len() {
            break;
        }
    }
    false
}

fn insert_after_frontmatter(source: &str, directive: &str) -> String {
    if let Some(split_at) = frontmatter_end_offset(source) {
        let mut out = String::with_capacity(source.len() + directive.len() + 2);
        out.push_str(&source[..split_at]);
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(directive);
        out.push('\n');
        out.push_str(&source[split_at..]);
        return out;
    }
    format!("{directive}\n{source}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_init_directives_with_optional_whitespace() {
        assert!(has_init_directive(
            "%%{init: {'theme': 'dark'}}%%\ngraph TD"
        ));
        assert!(has_init_directive(
            "%%{  init : {'theme': 'base'} }%%\ngraph TD"
        ));
        assert!(!has_init_directive("%% regular comment\ngraph TD"));
    }

    #[test]
    fn escapes_json_special_characters_and_formats_spacing() {
        let mut escaped = String::new();
        push_escaped_json_str(&mut escaped, "A \"quoted\" \\ font\n");
        assert_eq!(escaped, "A \\\"quoted\\\" \\\\ font\\n");

        let spaced = RenderOptions::with_theme(MermaidTheme::Dark)
            .node_spacing(32.0)
            .layer_spacing(48.0);
        let directive = inject_theme_directive("graph TD\nA-->B", &spaced, None);
        assert!(directive.contains("\"flowchart\": {\"nodeSpacing\": 32, \"rankSpacing\": 48}"));

        let invalid = RenderOptions {
            theme: MermaidTheme::Dark,
            node_spacing: Some(-5.0),
            layer_spacing: Some(f32::NAN),
            ..Default::default()
        };
        let invalid_dir = inject_theme_directive("graph TD\nA-->B", &invalid, None);
        assert!(!invalid_dir.contains("flowchart"));
    }
}
