//! Fixed-height viewports keep only the visible rows and a small overscan in
//! the Iced widget tree. All IDs, sorting and decisions belong to the model.
use super::{El, Message};
pub(super) use crate::widgets::{
    Window, caps, check, compact, field, icon_button, meta, path, scroll, separator, strip, tag,
};
use crate::{ui::Ui, widgets};
use iced::Task;
use iced::widget::{self, scrollable};

pub(super) const ROW: f32 = 34.;
pub(super) const HISTORY_ROW: f32 = 36.;
pub(super) const SNAPSHOT_ROW: f32 = 34.;
pub(super) const BLOCKER_ROW: f32 = 46.;
pub(super) const SEARCH: &str = "studio-search";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Changes,
    History,
    Evidence,
    Batch,
    Reuse,
    Blockers,
    Manifest,
    Notes,
}

impl List {
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Changes => "studio-changes",
            Self::History => "studio-events",
            Self::Evidence => "studio-evidence",
            Self::Batch => "studio-batch",
            Self::Reuse => "studio-reuse",
            Self::Blockers => "studio-blockers",
            Self::Manifest => "studio-preview",
            Self::Notes => "studio-notes",
        }
    }
    fn height(self) -> f32 {
        match self {
            Self::Changes => ROW,
            Self::History => HISTORY_ROW,
            Self::Evidence => SNAPSHOT_ROW,
            Self::Blockers => BLOCKER_ROW,
            Self::Batch | Self::Reuse | Self::Notes => 38.,
            Self::Manifest => ROW,
        }
    }
}

#[derive(Default)]
pub(super) struct Windows([Window; 8]);

impl Windows {
    pub(super) fn observe(&mut self, list: List, y: f32, height: f32) {
        self.0[list as usize] = Window { y, height };
    }

    pub(super) fn page_step(&self, list: List) -> isize {
        let height = self.0[list as usize].height;
        if height > 0. {
            ((height / list.height()).floor() as isize - 1).max(1)
        } else {
            6
        }
    }

    pub(super) fn jump(&mut self, list: List, i: usize) -> Task<Message> {
        // Allow context only if the selected row still fits in the viewport.
        let preceding = ((self.0[list as usize].height / list.height()) as usize)
            .saturating_sub(1)
            .min(4);
        self.0[list as usize].y = i.saturating_sub(preceding) as f32 * list.height();
        self.restore(list)
    }

    #[cfg(test)]
    pub(super) fn offset_for_test(&self, list: List) -> f32 {
        self.0[list as usize].y
    }

    pub(super) fn restore(&self, list: List) -> Task<Message> {
        widget::operation::scroll_to(
            list.id(),
            scrollable::AbsoluteOffset {
                x: 0.,
                y: self.0[list as usize].y,
            },
        )
    }

    pub(super) fn ensure_visible(&mut self, list: List, pos: usize) -> Task<Message> {
        let view = self.0[list as usize];
        let h = list.height();
        if view.height > h
            && pos as f32 * h >= view.y
            && (pos + 1) as f32 * h <= view.y + view.height
        {
            Task::none()
        } else {
            self.jump(list, pos)
        }
    }

    pub(super) fn list<'a>(
        &self,
        ui: Ui,
        list: List,
        count: usize,
        make: impl FnMut(usize) -> El<'a>,
    ) -> El<'a> {
        let window = self.0[list as usize];
        let mut table = widgets::rows(ui, window, list.height(), count, make);
        if matches!(list, List::Changes | List::History) {
            // Fixed headers and rows use the same seven-pixel trailing padding.
            // Keep the five-pixel rail within it so column offsets never drift.
            let rail = scrollable::Scrollbar::new().width(5).scroller_width(5);
            table = table.direction(scrollable::Direction::Vertical(rail));
        }
        table
            .id(list.id())
            .on_scroll(move |v| Message::Scroll(list, v.absolute_offset().y, v.bounds().height))
            .into()
    }
}
