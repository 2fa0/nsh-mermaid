//! Typed error definitions for headless Mermaid rendering.

use std::fmt;

/// Errors that can occur while rendering a Mermaid diagram.
///
/// Matching must end with a wildcard arm: the enum is `#[non_exhaustive]` so a new failure
/// (a queue that is full, a new budget) does not break every caller that matches on it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderError {
    /// Input source was empty or whitespace-only.
    EmptySource,
    /// Merman parsed the input without detecting a Mermaid diagram.
    NoDiagramDetected,
    /// Input source exceeded the configured byte ceiling.
    SourceTooLarge { bytes: usize, limit: usize },
    /// Rendered SVG output exceeded the configured byte ceiling.
    OutputTooLarge { bytes: usize, limit: usize },
    /// The diagram would need more memory than the renderer is willing to allocate.
    ///
    /// A terminal chart's canvas is sized by the data it contains, so a pathological input
    /// (thousands of categories times thousands of series) is refused with this error instead of
    /// spending gigabytes before failing.
    TooLarge(String),
    /// The render exceeded its configured time budget.
    Timeout,
    /// The render was cancelled before completion (for example, superseded by newer input).
    Cancelled,
    /// The render was never started: the scheduler's queue already held [`limit`](Self::QueueFull::limit)
    /// jobs, and none of them could be displaced by a higher-priority request.
    ///
    /// Distinct from [`Engine`](Self::Engine) and [`Timeout`](Self::Timeout): nothing was parsed,
    /// so a host may retry the same request later without treating it as a broken diagram.
    QueueFull { queued: usize, limit: usize },
    /// The render waited in the queue longer than the scheduler's queue budget and was dropped
    /// instead of running against text the host has possibly already replaced.
    QueueTimeout { waited_ms: u64 },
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
            Self::SourceTooLarge { bytes, limit } => write!(
                f,
                "Diagram is too large to render: source is {bytes} bytes, over the {limit}-byte limit"
            ),
            Self::OutputTooLarge { bytes, limit } => write!(
                f,
                "Diagram is too large to render: rendered SVG is {bytes} bytes, over the {limit}-byte limit"
            ),
            Self::TooLarge(message) => write!(f, "Diagram is too large to render: {message}"),
            Self::Timeout => write!(f, "Mermaid render timed out"),
            Self::Cancelled => write!(f, "Mermaid render was cancelled"),
            Self::QueueFull { queued, limit } => write!(
                f,
                "Render queue is full ({queued} of {limit} queued renders); retry when the transcript settles"
            ),
            Self::QueueTimeout { waited_ms } => write!(
                f,
                "Mermaid render waited {waited_ms} ms in the queue and was dropped"
            ),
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
        assert!(
            RenderError::SourceTooLarge {
                bytes: 200,
                limit: 128
            }
            .to_string()
            .contains("over the 128-byte limit")
        );
        assert!(
            RenderError::OutputTooLarge {
                bytes: 200,
                limit: 64
            }
            .to_string()
            .contains("rendered SVG")
        );
        assert!(RenderError::Timeout.to_string().contains("timed out"));
        assert!(RenderError::Cancelled.to_string().contains("cancelled"));
        assert_eq!(
            RenderError::Engine("boom".into()).to_string(),
            "Merman render error: boom"
        );
        assert!(
            RenderError::TooLarge("1000 categories".into())
                .to_string()
                .contains("too large")
        );
        let full = RenderError::QueueFull {
            queued: 128,
            limit: 128,
        };
        let message = full.to_string();
        assert!(message.contains("queue is full"), "{message}");
        assert!(message.contains("128"), "{message}");
        assert_eq!(
            full,
            RenderError::QueueFull {
                queued: 128,
                limit: 128
            }
        );
        assert!(
            RenderError::QueueTimeout { waited_ms: 10_000 }
                .to_string()
                .contains("10000 ms")
        );
    }
}
