//! Display state for source that is still being generated.
//!
//! A component re-renders on every `code` change. While an agent types the diagram, most
//! intermediate sources do not parse, so the naive "render or show the error" rule flashes
//! an error over the last valid diagram. [`ViewState`] keeps the last success per block and
//! decides what to show; the component only draws the result.

use std::sync::Arc;

use crate::engine::RenderedDiagram;
use crate::error::RenderError;

/// One render request as a host commits it: the text to render, the block it belongs to, and
/// whether that block is still being generated.
///
/// The three values travel together on purpose. Reading them from separate signals lets a
/// block switch pair one block's text with another's identity for a single render, which
/// would file the first block's diagram under the second. A commit is always built from one
/// set of values and applied as a whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    /// The source text to render.
    pub code: String,
    /// Identity of the code block, when the host tracks one.
    pub stream_id: Option<String>,
    /// `true` while the source is still being generated.
    pub streaming: bool,
    /// Whether `code` changed since the previous commit, or the host supplied new text along
    /// with this block. `false` means the host switched the block identity first and has not
    /// written the new block's text yet: the text still belongs to the previous block, so a
    /// success must not be filed under the new one.
    pub text_changed: bool,
}

impl Commit {
    /// A commit of `code` for `stream_id`, while `streaming`, with the text refreshed.
    pub fn new(code: impl Into<String>, stream_id: Option<String>, streaming: bool) -> Self {
        Self {
            code: code.into(),
            stream_id,
            streaming,
            text_changed: true,
        }
    }

    /// The same text (and whether it is new) for the block it turned out to belong to.
    pub fn with_block(mut self, stream_id: Option<String>, streaming: bool) -> Self {
        self.stream_id = stream_id;
        self.streaming = streaming;
        self
    }

    /// The newest text, keeping the block identity and whether the text is new.
    pub fn with_text(mut self, code: impl Into<String>) -> Self {
        self.code = code.into();
        self
    }

    /// A commit for a block the host just switched to, before it wrote that block's text.
    pub fn unchanged_text(
        code: impl Into<String>,
        stream_id: Option<String>,
        streaming: bool,
    ) -> Self {
        Self {
            code: code.into(),
            stream_id,
            streaming,
            text_changed: false,
        }
    }
}

/// What a view should draw for one render attempt.
#[derive(Debug, Clone, PartialEq)]
pub enum ViewContent {
    /// A diagram to show: the current one, or the last valid one while streaming.
    ///
    /// Shared, not owned: the render cache holds the same handle, so showing a cached diagram
    /// copies no SVG and no base64 URI.
    Diagram(Arc<RenderedDiagram>),
    /// Streaming, nothing valid yet: keep the layout quiet instead of showing an error.
    Placeholder,
    /// Not streaming: the source failed and there is no reason to hide it.
    Error(RenderError),
}

/// The last valid diagram of the code block currently shown.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ViewState {
    stream_id: Option<String>,
    last_ok: Option<Arc<RenderedDiagram>>,
    /// A block arrived before its own text did. While set, nothing is drawn or retained: the
    /// text on hand still belongs to the previous block, and re-rendering it (a theme change,
    /// say) must not file it under the new one either.
    awaiting_text: bool,
}

impl ViewState {
    /// A state that has shown nothing yet, for `stream_id` (or for hosts that pass none).
    pub fn new(stream_id: Option<String>) -> Self {
        Self {
            stream_id,
            last_ok: None,
            awaiting_text: false,
        }
    }

    /// Applies the block bookkeeping of one commit, without a result.
    fn observe(&mut self, commit: &Commit) {
        let block_changed = self.stream_id.as_deref() != commit.stream_id.as_deref();
        if block_changed {
            self.stream_id = commit.stream_id.clone();
            self.last_ok = None;
            // The host switched blocks before writing the new text: whatever parses here was
            // written for the previous block, so wait for text that belongs to this one.
            self.awaiting_text = !commit.text_changed;
        } else if commit.text_changed {
            self.awaiting_text = false;
        }
    }

    /// The block the retained diagram belongs to.
    pub fn stream_id(&self) -> Option<&str> {
        self.stream_id.as_deref()
    }

    /// The last valid diagram, if the current block has produced one.
    pub fn last_ok(&self) -> Option<&Arc<RenderedDiagram>> {
        self.last_ok.as_ref()
    }

    /// Whether the current block's own text has not arrived yet.
    pub fn is_awaiting_text(&self) -> bool {
        self.awaiting_text
    }

    /// Records a commit whose result is not known yet, and returns what to draw meanwhile.
    ///
    /// A render that has to happen elsewhere (a background thread, a rasterizer) leaves a gap
    /// between the commit and its result. Filling that gap with the wrong thing is what makes
    /// a view flicker or leak: a new block must show nothing while its own diagram is being
    /// drawn, while the same block keeps the diagram it already shows.
    ///
    /// This does the same block bookkeeping as [`ViewState::content`], so calling `content`
    /// with the same commit afterwards sees no change and does not drop the retained diagram.
    pub fn begin(&mut self, commit: &Commit) -> ViewContent {
        self.observe(commit);
        if self.awaiting_text {
            return ViewContent::Placeholder;
        }
        match self.last_ok.as_ref() {
            Some(diagram) => ViewContent::Diagram(Arc::clone(diagram)),
            None => ViewContent::Placeholder,
        }
    }

    /// Records one render attempt and returns what to draw.
    ///
    /// The commit's `stream_id` identifies the code block; a new id drops the retained
    /// diagram first, so a reused component never shows the previous block's diagram. A new
    /// block whose text was not refreshed (see [`Commit::unchanged_text`]) shows nothing — on
    /// this call and on every later one — until its own text arrives. Outside streaming mode a
    /// failed render is returned as [`ViewContent::Error`] but keeps the retained diagram for a
    /// later streaming attempt.
    pub fn content(
        &mut self,
        commit: &Commit,
        result: Result<Arc<RenderedDiagram>, RenderError>,
    ) -> ViewContent {
        self.observe(commit);
        if self.awaiting_text {
            return ViewContent::Placeholder;
        }

        match result {
            Ok(diagram) => {
                self.last_ok = Some(diagram.clone());
                ViewContent::Diagram(diagram)
            }
            Err(err) if !commit.streaming => ViewContent::Error(err),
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

    fn diagram(width: f32) -> Arc<RenderedDiagram> {
        Arc::new(RenderedDiagram {
            svg: format!("<svg width=\"{width}\"/>"),
            data_uri: format!("data:image/svg+xml;base64,{width}"),
            width,
            height: width / 2.0,
        })
    }

    fn commit(code: &str, stream_id: Option<&str>, streaming: bool) -> Commit {
        Commit::new(code, stream_id.map(str::to_owned), streaming)
    }

    fn render(width: f32) -> Result<Arc<RenderedDiagram>, RenderError> {
        Ok(diagram(width))
    }

    fn parse_error() -> Result<Arc<RenderedDiagram>, RenderError> {
        Err(RenderError::Engine("unclosed bracket".into()))
    }

    /// One component through the whole streaming sequence: partial text, error, block switch
    /// without new text, and the final text of the new block.
    #[test]
    fn streaming_keeps_the_last_valid_diagram_until_generation_ends() {
        let mut state = ViewState::new(Some("A".into()));
        let a = |streaming| commit("flowchart LR\nA-->B", Some("A"), streaming);

        assert_eq!(
            state.content(&a(true), parse_error()),
            ViewContent::Placeholder
        );
        assert_eq!(
            state.content(&a(true), render(2.0)),
            ViewContent::Diagram(diagram(2.0))
        );
        // A half-typed source keeps the previous diagram on screen.
        assert_eq!(
            state.content(&a(true), parse_error()),
            ViewContent::Diagram(diagram(2.0))
        );
        assert_eq!(
            state.content(&a(false), parse_error()),
            ViewContent::Error(RenderError::Engine("unclosed bracket".into()))
        );
        assert_eq!(
            state.content(&a(false), render(5.0)),
            ViewContent::Diagram(diagram(5.0))
        );
        // A new code block starts empty: the previous block's diagram must not leak in.
        assert_eq!(
            state.content(&commit("", Some("B"), true), Err(RenderError::EmptySource)),
            ViewContent::Placeholder
        );
        assert_eq!(state.last_ok(), None);
    }

    /// §04 of the review: the text and the block identity are committed as one value, and a
    /// switch that arrives before the new text draws nothing.
    #[test]
    fn a_block_switch_drops_the_previous_diagram_before_anything_is_drawn() {
        let mut state = ViewState::new(Some("A".into()));
        state.content(&commit("flowchart LR\nA-->B", Some("A"), true), render(6.0));

        // The first commit for B carries B's own half-written text, never A's.
        let swap = commit("sequenceDiagram\n  App->>Ext", Some("B"), true);
        assert_eq!(
            state.content(&swap, parse_error()),
            ViewContent::Placeholder
        );
        assert_eq!(state.stream_id(), Some("B"));
        assert_eq!(state.last_ok(), None, "A's diagram leaves with A");

        // A host that writes the new id before the new text commits A's text with B's id;
        // that success belongs to A and must not be filed under B.
        let mut state = ViewState::new(Some("A".into()));
        state.content(&commit("flowchart LR\nA-->B", Some("A"), true), render(7.0));
        let stale = Commit::unchanged_text("flowchart LR\nA-->B", Some("B".into()), true);
        assert_eq!(state.content(&stale, render(7.0)), ViewContent::Placeholder);
        assert_eq!(state.last_ok(), None);
        assert!(state.is_awaiting_text());

        // §02 of the audit: a second render of the same commit (a theme change, a resize) must
        // not slip the old text in through the "block already switched" door.
        assert_eq!(state.content(&stale, render(7.0)), ViewContent::Placeholder);
        assert_eq!(state.last_ok(), None);

        // B's own text ends the wait: invalid, valid, invalid keeps B's diagram.
        let b_invalid = Commit::new("sequenceDiagram\n  A->>", Some("B".into()), true);
        assert_eq!(
            state.content(&b_invalid, parse_error()),
            ViewContent::Placeholder
        );
        assert!(!state.is_awaiting_text());
        let b_valid = Commit::new("sequenceDiagram\n  A->>B: hi", Some("B".into()), true);
        assert_eq!(
            state.content(&b_valid, render(8.0)),
            ViewContent::Diagram(diagram(8.0))
        );
        assert_eq!(
            state.content(&b_invalid, parse_error()),
            ViewContent::Diagram(diagram(8.0))
        );
    }

    /// A render that runs elsewhere leaves a gap: the gap shows the block's own diagram, never
    /// the previous block's.
    #[test]
    fn begin_keeps_the_current_block_and_clears_a_new_one() {
        let mut state = ViewState::new(Some("A".into()));
        assert_eq!(
            state.begin(&commit("flowchart LR\nA-->B", Some("A"), true)),
            ViewContent::Placeholder,
            "nothing has been rendered yet"
        );
        assert_eq!(
            state.content(&commit("flowchart LR\nA-->B", Some("A"), true), render(1.0)),
            ViewContent::Diagram(diagram(1.0))
        );

        // Same block, next chunk of text: keep showing the diagram that is already there.
        assert_eq!(
            state.begin(&commit("flowchart LR\nA-->B\n", Some("A"), true)),
            ViewContent::Diagram(diagram(1.0))
        );

        // New block: its diagram is not ready, so the gap stays empty.
        assert_eq!(
            state.begin(&commit("sequenceDiagram\n  A->>B", Some("B"), true)),
            ViewContent::Placeholder
        );
        assert_eq!(state.last_ok(), None);
    }

    /// The `content` that follows a `begin` must not treat the commit as a second block switch.
    #[test]
    fn a_result_after_begin_still_lands_in_the_block_that_asked_for_it() {
        let mut state = ViewState::new(Some("A".into()));
        state.content(&commit("flowchart LR\nA-->B", Some("A"), true), render(1.0));

        let next = commit("sequenceDiagram\n  A->>B: hi", Some("B"), true);
        assert_eq!(state.begin(&next), ViewContent::Placeholder);
        assert_eq!(
            state.content(&next, render(2.0)),
            ViewContent::Diagram(diagram(2.0))
        );
        assert_eq!(state.stream_id(), Some("B"));
    }

    /// A block whose text has not arrived shows nothing, whether the wait is entered through
    /// `content` or through `begin`.
    #[test]
    fn begin_waits_for_a_new_blocks_own_text() {
        let mut state = ViewState::new(Some("A".into()));
        state.content(&commit("flowchart LR\nA-->B", Some("A"), true), render(1.0));
        let stale = Commit::unchanged_text("flowchart LR\nA-->B", Some("B".into()), true);
        assert_eq!(state.begin(&stale), ViewContent::Placeholder);
        assert!(state.is_awaiting_text());
        assert_eq!(state.last_ok(), None);
        assert_eq!(
            state.begin(&Commit::new(
                "sequenceDiagram\n  A->>B: hi",
                Some("B".into()),
                true
            )),
            ViewContent::Placeholder
        );
        assert!(!state.is_awaiting_text());
    }

    #[test]
    fn a_host_without_block_ids_keeps_its_own_last_diagram() {
        let mut state = ViewState::default();
        assert_eq!(
            state.content(&commit("A-->B", None, true), render(1.0)),
            ViewContent::Diagram(diagram(1.0))
        );
        assert_eq!(
            state.content(&commit("A-->B[", None, true), parse_error()),
            ViewContent::Diagram(diagram(1.0))
        );
    }

    #[test]
    fn switching_a_preset_keeps_streaming_fallbacks_working() {
        // A theme change re-renders the same source; if it fails while streaming the last
        // valid diagram stays, which is what step 3 of the acceptance script checks.
        let mut state = ViewState::new(Some("A".into()));
        state.content(&commit("A-->B", Some("A"), true), render(3.0));
        assert_eq!(
            state.content(&commit("A-->B[", Some("A"), true), parse_error()),
            ViewContent::Diagram(diagram(3.0))
        );
    }

    #[test]
    fn a_late_failure_after_success_outside_streaming_reports_the_error() {
        let mut state = ViewState::new(Some("A".into()));
        state.content(&commit("A-->B", Some("A"), false), render(4.0));
        assert_eq!(
            state.content(&commit("", Some("A"), false), Err(RenderError::EmptySource)),
            ViewContent::Error(RenderError::EmptySource)
        );
        // The retained diagram survives, so pressing "generate" again shows it while streaming.
        assert_eq!(
            state.content(&commit("A-->", Some("A"), true), parse_error()),
            ViewContent::Diagram(diagram(4.0))
        );
    }
}
