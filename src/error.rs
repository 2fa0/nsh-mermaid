//! Typed error definitions for headless Mermaid rendering.

use std::fmt;

/// Errors that can occur while rendering a Mermaid diagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    /// Input source was empty or whitespace-only.
    EmptySource,
    /// Merman parsed the input without detecting a Mermaid diagram.
    NoDiagramDetected,
    /// The diagram would need more memory than the renderer is willing to allocate.
    ///
    /// A terminal chart's canvas is sized by the data it contains, so a pathological input
    /// (thousands of categories times thousands of series) is refused with this error instead of
    /// spending gigabytes before failing.
    TooLarge(String),
    /// Underlying Merman layout or SVG rendering failure.
    Engine(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySource => write!(f, "Mermaid source is empty"),
            Self::NoDiagramDetected => {
                write!(f, "Source did not contain a recognizable Mermaid diagram")
            }
            Self::TooLarge(message) => write!(f, "Diagram is too large to render: {message}"),
            Self::Engine(msg) => write!(f, "Merman render error: {msg}"),
        }
    }
}

impl std::error::Error for RenderError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_all_error_variants_clearly() {
        assert!(RenderError::EmptySource.to_string().contains("empty"));
        assert!(
            RenderError::NoDiagramDetected
                .to_string()
                .contains("recognizable")
        );
        assert_eq!(
            RenderError::Engine("boom".into()).to_string(),
            "Merman render error: boom"
        );
        assert!(
            RenderError::TooLarge("1000 categories".into())
                .to_string()
                .contains("too large")
        );
    }
}
