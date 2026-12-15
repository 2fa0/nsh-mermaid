//! Display state for source that is still being generated.
//!
//! A component re-renders on every `code` change. While an agent types the diagram, most
//! intermediate sources do not parse, so the naive "render or show the error" rule flashes
//! an error over the last valid diagram. [`ViewState`] keeps the last success per block and
//! decides what to show; the component only draws the result.

use crate::engine::RenderedDiagram;
use crate::error::RenderError;

/// What a view should draw for one render attempt.
#[derive(Debug, Clone, PartialEq)]
pub enum ViewContent {
    /// A diagram to show: the current one, or the last valid one while streaming.
    Diagram(RenderedDiagram),
    /// Streaming, nothing valid yet: keep the layout quiet instead of showing an error.
    Placeholder,
    /// Not streaming: the source failed and there is no reason to hide it.
    Error(RenderError),
}

/// The last valid diagram of the code block currently shown.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ViewState {
    stream_id: Option<String>,
    last_ok: Option<RenderedDiagram>,
}

impl ViewState {
    /// A state that has shown nothing yet, for `stream_id` (or for hosts that pass none).
    pub fn new(stream_id: Option<String>) -> Self {
        Self {
            stream_id,
            last_ok: None,
        }
    }

    /// The block the retained diagram belongs to.
    pub fn stream_id(&self) -> Option<&str> {
        self.stream_id.as_deref()
    }

    /// The last valid diagram, if the current block has produced one.
    pub fn last_ok(&self) -> Option<&RenderedDiagram> {
        self.last_ok.as_ref()
    }

    /// Records one render attempt and returns what to draw.
    ///
    /// `stream_id` identifies the code block; a new id drops the retained diagram first, so a
    /// reused component never shows the previous block's diagram. Outside streaming mode a
    /// failed render is returned as [`ViewContent::Error`] but keeps the retained diagram for a
    /// later streaming attempt.
    pub fn content(
        &mut self,
        stream_id: Option<&str>,
        streaming: bool,
        result: Result<RenderedDiagram, RenderError>,
    ) -> ViewContent {
        if self.stream_id.as_deref() != stream_id {
            self.stream_id = stream_id.map(str::to_owned);
            self.last_ok = None;
        }

        match result {
            Ok(diagram) => {
                self.last_ok = Some(diagram.clone());
                ViewContent::Diagram(diagram)
            }
            Err(err) if !streaming => ViewContent::Error(err),
            Err(_) => match self.last_ok.clone() {
                Some(diagram) => ViewContent::Diagram(diagram),
                None => ViewContent::Placeholder,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diagram(width: f32) -> RenderedDiagram {
        RenderedDiagram {
            svg: format!("<svg width=\"{width}\"/>"),
            data_uri: format!("data:image/svg+xml;base64,{width}"),
            width,
            height: width / 2.0,
        }
    }

    fn render(width: f32) -> Result<RenderedDiagram, RenderError> {
        Ok(diagram(width))
    }

    fn parse_error() -> Result<RenderedDiagram, RenderError> {
        Err(RenderError::Engine("unclosed bracket".into()))
    }

    /// The acceptance script of `docs/improvement-plan.md` §01, steps 1-6 on one component.
    #[test]
    fn streaming_keeps_the_last_valid_diagram_until_generation_ends() {
        let mut state = ViewState::new(Some("A".into()));

        assert_eq!(
            state.content(Some("A"), true, parse_error()),
            ViewContent::Placeholder
        );
        assert_eq!(
            state.content(Some("A"), true, render(2.0)),
            ViewContent::Diagram(diagram(2.0))
        );
        // A half-typed source keeps the previous diagram on screen.
        assert_eq!(
            state.content(Some("A"), true, parse_error()),
            ViewContent::Diagram(diagram(2.0))
        );
        assert_eq!(
            state.content(Some("A"), false, parse_error()),
            ViewContent::Error(RenderError::Engine("unclosed bracket".into()))
        );
        assert_eq!(
            state.content(Some("A"), false, render(5.0)),
            ViewContent::Diagram(diagram(5.0))
        );
        // A new code block starts empty: the previous block's diagram must not leak in.
        assert_eq!(
            state.content(Some("B"), true, Err(RenderError::EmptySource)),
            ViewContent::Placeholder
        );
        assert_eq!(state.last_ok(), None);
    }

    #[test]
    fn a_host_without_block_ids_keeps_its_own_last_diagram() {
        let mut state = ViewState::default();
        assert_eq!(
            state.content(None, true, render(1.0)),
            ViewContent::Diagram(diagram(1.0))
        );
        assert_eq!(
            state.content(None, true, parse_error()),
            ViewContent::Diagram(diagram(1.0))
        );
    }

    #[test]
    fn switching_a_preset_keeps_streaming_fallbacks_working() {
        // A theme change re-renders the same source; if it fails while streaming the last
        // valid diagram stays, which is what step 3 of the acceptance script checks.
        let mut state = ViewState::new(Some("A".into()));
        state.content(Some("A"), true, render(3.0));
        assert_eq!(
            state.content(Some("A"), true, parse_error()),
            ViewContent::Diagram(diagram(3.0))
        );
    }

    #[test]
    fn a_late_failure_after_success_outside_streaming_reports_the_error() {
        let mut state = ViewState::new(Some("A".into()));
        state.content(Some("A"), false, render(4.0));
        assert_eq!(
            state.content(Some("A"), false, Err(RenderError::EmptySource)),
            ViewContent::Error(RenderError::EmptySource)
        );
        // The retained diagram survives, so pressing "generate" again shows it while streaming.
        assert_eq!(
            state.content(Some("A"), true, parse_error()),
            ViewContent::Diagram(diagram(4.0))
        );
    }
}
