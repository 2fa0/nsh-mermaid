use nsh_core::prelude::*;

use crate::engine::{MermaidTheme, render_mermaid_svg};

/// Props for [`MermaidView`], shared across Rust and TSX callers.
#[derive(Debug, Clone, PartialEq, Props)]
pub struct MermaidViewProps {
    /// Mermaid diagram source text (e.g. `flowchart TD\nA --> B`).
    pub code: Prop<String>,
    /// Theme name: `"default"`, `"dark"`, `"forest"`, `"neutral"`, or `"base"`.
    #[prop(default = "default".to_string())]
    pub theme: Prop<String>,
    /// Optional explicit width in logical points; defaults to the SVG's natural width.
    pub width: Prop<Option<f32>>,
    /// Optional explicit height in logical points; defaults to the SVG's natural height.
    pub height: Prop<Option<f32>>,
    /// Optional accessible label for screen readers.
    pub label: Prop<Option<String>>,
}

/// Native Mermaid diagram view rendered headlessly via Merman + NSH's built-in `resvg` `<Image>`.
#[component]
pub fn MermaidView(props: MermaidViewProps) -> impl IntoElement {
    let rendered = computed(move || {
        let source = props.code.get();
        let theme = MermaidTheme::from_str_lossy(&props.theme.get());
        render_mermaid_svg(&source, theme)
    });

    view().child(dynamic(move || match rendered.get() {
        Ok(diagram) => {
            let w = props.width.get().unwrap_or(diagram.width);
            let h = props.height.get().unwrap_or(diagram.height);
            let label = props
                .label
                .get()
                .unwrap_or_else(|| "Mermaid diagram".to_string());

            image(diagram.data_uri)
                .w(px(w))
                .h(px(h))
                .label(label)
                .into_element()
        }
        Err(err) => view()
            .p_3()
            .rounded_md()
            .child(text(format!("Mermaid render error: {err}")))
            .into_element(),
    }))
}
