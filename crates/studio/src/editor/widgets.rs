//! Fixed-height viewports keep only the visible rows and a small overscan in
//! the Iced widget tree. All IDs, sorting and decisions belong to the model.
use super::{El, Message};
use crate::ui::{Kind, Ui};
use iced::widget::{self, checkbox, column, container, row, scrollable, space, text_input};
use iced::{Alignment, Border, Color, Length::Fill, Task};
use std::ops::Range;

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
        }
    }
    fn height(self) -> f32 {
        match self {
            Self::Changes => ROW,
            Self::History => HISTORY_ROW,
            Self::Evidence => SNAPSHOT_ROW,
            Self::Blockers => BLOCKER_ROW,
            Self::Batch | Self::Reuse => 38.,
            Self::Manifest => ROW,
        }
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub(super) struct Window {
    pub y: f32,
    pub height: f32,
}

impl Window {
    pub(super) fn range(self, count: usize, h: f32, available: f32) -> Range<usize> {
        let viewport = self.height.max(available).max(h);
        let y = self.y.clamp(0., (count as f32 * h - viewport).max(0.));
        let from = ((y / h).floor() as usize).saturating_sub(3);
        // Keep the bottom row in view during a resize, before Iced has
        // reported the new viewport. The top spacer always counts real rows.
        let to = (((self.y + viewport) / h).ceil() as usize + 3).min(count);
        from.min(count)..to
    }
}

#[derive(Default)]
pub(super) struct Windows([Window; 7]);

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
        mut make: impl FnMut(usize) -> El<'a>,
    ) -> El<'a> {
        let h = list.height();
        let range = self.0[list as usize].range(count, h, ui.height);
        let mut rows = column![space().height(range.start as f32 * h)].width(Fill);
        let remaining = count.saturating_sub(range.end);
        for i in range {
            rows = rows.push(container(make(i)).width(Fill).height(h).clip(true));
        }
        let rows = rows.push(space().height(remaining as f32 * h));
        let mut table = scroll(ui, rows);
        if matches!(list, List::Changes | List::History) {
            // Fixed headers and rows use the same seven-pixel trailing padding.
            // Keep the five-pixel rail within it so column offsets never drift.
            let rail = scrollable::Scrollbar::new().width(5).scroller_width(5);
            table = table.direction(scrollable::Direction::Vertical(rail));
        }
        table
            .id(list.id())
            .width(Fill)
            .height(Fill)
            .on_scroll(move |v| Message::Scroll(list, v.absolute_offset().y, v.bounds().height))
            .into()
    }
}

pub(super) fn compact<'a>(
    ui: Ui,
    label: impl Into<String>,
    kind: Kind,
    action: Option<Message>,
) -> El<'a> {
    ui.button(label, kind)
        .height(28)
        .padding([3, 8])
        .on_press_maybe(action)
        .into()
}

pub(super) fn icon_button<'a>(
    ui: Ui,
    icon: &str,
    label: impl Into<String>,
    kind: Kind,
    action: Option<Message>,
) -> El<'a> {
    let ink = if action.is_none() {
        ui.p.muted
    } else if matches!(kind, Kind::Primary) {
        ui.p.ink
    } else {
        ui.p.text
    };
    ui.action(
        container(
            row![ui.icon(icon, 15., ink), ui.bold(label).size(13).color(ink)]
                .spacing(8)
                .align_y(Alignment::Center),
        )
        .center_y(Fill),
        kind,
    )
    .height(32)
    .padding([5, 10])
    .on_press_maybe(action)
    .into()
}

pub(super) fn field<'a>(
    ui: Ui,
    label: &str,
    value: &str,
    action: fn(String) -> Message,
) -> widget::TextInput<'a, Message> {
    text_input(label, value)
        .font(crate::ui::INTER)
        .size(13)
        .padding([7, 10])
        .on_input(action)
        .style(move |_, status| {
            let focused = matches!(status, text_input::Status::Focused { .. });
            text_input::Style {
                background: ui.p.raised.into(),
                border: Border {
                    width: if focused { 3. } else { 1. },
                    color: if focused { ui.p.blue } else { ui.p.control },
                    radius: 5.into(),
                },
                icon: ui.p.muted,
                placeholder: ui.p.muted,
                value: ui.p.text,
                selection: ui.p.selected,
            }
        })
}

pub(super) fn check<'a>(
    ui: Ui,
    label: impl Into<String>,
    checked: bool,
    action: Message,
) -> El<'a> {
    checkbox(checked)
        .label(label.into())
        .size(14)
        .spacing(8)
        .text_size(13)
        .on_toggle(move |_| action.clone())
        .style(move |_, _| checkbox::Style {
            background: if checked { ui.p.sun } else { ui.p.bg }.into(),
            icon_color: ui.p.ink,
            border: Border {
                width: 1.,
                color: if checked { ui.p.gold } else { ui.p.control },
                radius: 4.into(),
            },
            text_color: Some(ui.p.text),
        })
        .into()
}

pub(super) fn meta(ui: Ui, value: impl Into<String>) -> widget::Text<'static> {
    ui.text(value).size(12).color(ui.p.muted)
}

pub(super) fn caps(ui: Ui, value: impl Into<String>) -> widget::Text<'static> {
    ui.bold(value.into().to_uppercase())
        .size(11)
        .color(ui.p.muted)
}

pub(super) fn tag<'a>(ui: Ui, value: impl Into<String>, color: Color) -> El<'a> {
    container(ui.mono(value).color(color).size(12))
        .style(move |_| container::Style {
            background: Some(ui.p.raised.into()),
            border: Border {
                width: 1.,
                color: ui.p.edge,
                radius: 4.into(),
            },
            ..Default::default()
        })
        .padding([4, 8])
        .into()
}

pub(super) fn path<'a>(ui: Ui, value: impl Into<String>) -> El<'a> {
    ui.mono(value)
        .size(12)
        .color(ui.p.muted)
        .wrapping(widget::text::Wrapping::Glyph)
        .into()
}

pub(super) fn separator<'a>(ui: Ui) -> El<'a> {
    container(space())
        .width(1)
        .height(Fill)
        .style(move |_| container::Style::default().background(ui.p.line))
        .into()
}

fn bar() -> scrollable::Scrollbar {
    scrollable::Scrollbar::new()
        .width(5)
        .scroller_width(5)
        .spacing(6)
}

/// Reserve a slim gutter. Iced's default floating rail obscures the counts in
/// narrow project trees and the last characters of long evidence paths.
pub(super) fn scroll<'a>(ui: Ui, content: impl Into<El<'a>>) -> widget::Scrollable<'a, Message> {
    scrollable(content)
        .direction(scrollable::Direction::Vertical(bar()))
        .style(move |theme, status| {
            let mut style = scrollable::default(theme, status);
            for rail in [&mut style.horizontal_rail, &mut style.vertical_rail] {
                rail.background = Some(ui.p.line.into());
                rail.scroller.background = ui.p.control.into();
                rail.scroller.border.radius = 3.into();
            }
            style
        })
}

pub(super) fn strip<'a>(ui: Ui, content: impl Into<El<'a>>) -> widget::Scrollable<'a, Message> {
    scroll(ui, content).direction(scrollable::Direction::Horizontal(bar().spacing(3)))
}
