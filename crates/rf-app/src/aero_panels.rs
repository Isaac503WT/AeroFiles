//! Extracted overlay/drawer state introduced around AeroFiles v0.6.0 so `workspace.rs` stays leaner.
//! Holds Aero Rename (`BulkRename`), Deep Search (`DeepSearchView`), and the integrated ConPTY
//! terminal drawer (`TerminalPane`) alongside their GPUI subscriptions.

use std::path::PathBuf;

use gpui_kit::*;

use crate::bulk_rename::{BulkRename, BulkRenameEvent};
use crate::deep_search_view::{DeepSearchEvent, DeepSearchView};
use crate::terminal_pane::{TerminalEvent, TerminalPane};

/// Sub-state owned inline by `Workspace` (zero extra heap indirection).
#[derive(Default)]
pub(crate) struct AeroPanels {
    pub bulk: Option<Entity<BulkRename>>,
    pub _bulk_sub: Option<Subscription>,
    pub deep_search: Option<Entity<DeepSearchView>>,
    pub _deep_search_sub: Option<Subscription>,
    pub terminal: Option<Entity<TerminalPane>>,
    pub _terminal_sub: Option<Subscription>,
}

impl AeroPanels {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn any_modal_open(&self) -> bool {
        self.bulk.is_some() || self.deep_search.is_some()
    }

    pub fn terminal_element(&self) -> Option<Entity<TerminalPane>> {
        self.terminal.clone()
    }

    pub fn close_bulk(&mut self) {
        self.bulk = None;
        self._bulk_sub = None;
    }

    pub fn close_deep_search(&mut self) {
        self.deep_search = None;
        self._deep_search_sub = None;
    }

    pub fn close_terminal(&mut self) {
        self.terminal = None;
        self._terminal_sub = None;
    }

    pub fn attach_bulk(&mut self, entity: Entity<BulkRename>, sub: Subscription) {
        self.bulk = Some(entity);
        self._bulk_sub = Some(sub);
    }

    pub fn attach_deep_search(&mut self, entity: Entity<DeepSearchView>, sub: Subscription) {
        self.deep_search = Some(entity);
        self._deep_search_sub = Some(sub);
    }

    pub fn attach_terminal(&mut self, entity: Entity<TerminalPane>, sub: Subscription) {
        self.terminal = Some(entity);
        self._terminal_sub = Some(sub);
    }

    /// Renders modal overlays (`Aero Rename`, `Deep Search`) with occlusion veils.
    pub fn render_overlays(&self) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if let Some(br) = self.bulk.clone() {
            out.push(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(hsla(0., 0., 0., 0.3))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(br)
                    .into_any_element(),
            );
        }
        if let Some(ds) = self.deep_search.clone() {
            out.push(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(hsla(0., 0., 0., 0.35))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(ds)
                    .into_any_element(),
            );
        }
        out
    }

    pub fn new_bulk_entity(
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<crate::workspace::Workspace>,
    ) -> Entity<BulkRename> {
        cx.new(|cx| BulkRename::new(paths, window, cx))
    }

    pub fn new_deep_search_entity(
        root: PathBuf,
        window: &mut Window,
        cx: &mut Context<crate::workspace::Workspace>,
    ) -> Entity<DeepSearchView> {
        cx.new(|cx| DeepSearchView::new(root, window, cx))
    }

    pub fn new_terminal_entity(
        cwd: PathBuf,
        window: &mut Window,
        cx: &mut Context<crate::workspace::Workspace>,
    ) -> Entity<TerminalPane> {
        cx.new(|cx| TerminalPane::new(cwd, window, cx))
    }

    pub fn bulk_event_is_close(ev: &BulkRenameEvent) -> bool {
        matches!(ev, BulkRenameEvent::Close)
    }

    pub fn deep_search_target(ev: &DeepSearchEvent) -> Option<PathBuf> {
        match ev {
            DeepSearchEvent::Close => None,
            DeepSearchEvent::Reveal(p) => Some(p.clone()),
        }
    }

    pub fn terminal_event_is_close(ev: &TerminalEvent) -> bool {
        matches!(ev, TerminalEvent::Close)
    }
}

#[cfg(test)]
mod tests {
    use super::AeroPanels;

    #[test]
    fn default_panels_have_no_open_modal_or_terminal() {
        let panels = AeroPanels::new();
        assert!(!panels.any_modal_open());
        assert!(panels.terminal_element().is_none());
        assert!(panels.render_overlays().is_empty());
    }
}
