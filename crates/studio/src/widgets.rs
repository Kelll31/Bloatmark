//! Small controls shared by the working pages, and lists that keep only the
//! visible rows in the widget tree.
use crate::ui::{Kind, Ui};
use iced::widget::{self, checkbox, column, container, row, scrollable, space, text_input};
use iced::{Alignment, Border, Color, Element, Length::Fill};
use std::ops::Range;

type El<'a, M> = Element<'a, M>;

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Window {
    pub y: f32,
    pub height: f32,
}

impl Window {
    pub(crate) fn range(self, count: usize, h: f32, available: f32) -> Range<usize> {
        let viewport = self.height.max(available).max(h);
        let y = self.y.clamp(0., (count as f32 * h - viewport).max(0.));
        let from = ((y / h).floor() as usize).saturating_sub(3);
        // Keep the bottom row in view during a resize, before Iced has
        // reported the new viewport. The top spacer always counts real rows.
        let to = (((self.y + viewport) / h).ceil() as usize + 3).min(count);
        from.min(count)..to
    }
}

/// Rows of one height inside a scrolling area. The caller adds the id and the
/// reaction to scrolling.
pub(crate) fn rows<'a, M: 'a>(
    ui: Ui,
    window: Window,
    height: f32,
    count: usize,
    mut make: impl FnMut(usize) -> El<'a, M>,
) -> widget::Scrollable<'a, M> {
    let range = window.range(count, height, ui.height);
    let mut rows = column![space().height(range.start as f32 * height)].width(Fill);
    let remaining = count.saturating_sub(range.end);
    for i in range {
        rows = rows.push(container(make(i)).width(Fill).height(height).clip(true));
    }
    let rows = rows.push(space().height(remaining as f32 * height));
    scroll(ui, rows).width(Fill).height(Fill)
}

pub(crate) fn compact<'a, M: Clone + 'a>(
    ui: Ui,
    label: impl Into<String>,
    kind: Kind,
    action: Option<M>,
) -> El<'a, M> {
    ui.button(label, kind)
        .height(28)
        .padding([3, 8])
        .on_press_maybe(action)
        .into()
}

pub(crate) fn icon_button<'a, M: Clone + 'a>(
    ui: Ui,
    icon: &str,
    label: impl Into<String>,
    kind: Kind,
    action: Option<M>,
) -> El<'a, M> {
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

pub(crate) fn field<'a, M: Clone + 'a>(
    ui: Ui,
    label: &str,
    value: &str,
    action: impl Fn(String) -> M + 'a,
) -> widget::TextInput<'a, M> {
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

pub(crate) fn check<'a, M: Clone + 'a>(
    ui: Ui,
    label: impl Into<String>,
    checked: bool,
    action: M,
) -> El<'a, M> {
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

pub(crate) fn meta(ui: Ui, value: impl Into<String>) -> widget::Text<'static> {
    ui.text(value).size(12).color(ui.p.muted)
}

pub(crate) fn caps(ui: Ui, value: impl Into<String>) -> widget::Text<'static> {
    ui.bold(value.into().to_uppercase())
        .size(11)
        .color(ui.p.muted)
}

pub(crate) fn tag<'a, M: 'a>(ui: Ui, value: impl Into<String>, color: Color) -> El<'a, M> {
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

pub(crate) fn path<'a, M: 'a>(ui: Ui, value: impl Into<String>) -> El<'a, M> {
    ui.mono(value)
        .size(12)
        .color(ui.p.muted)
        .wrapping(widget::text::Wrapping::Glyph)
        .into()
}

pub(crate) fn separator<'a, M: 'a>(ui: Ui) -> El<'a, M> {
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
pub(crate) fn scroll<'a, M: 'a>(
    ui: Ui,
    content: impl Into<El<'a, M>>,
) -> widget::Scrollable<'a, M> {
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

pub(crate) fn strip<'a, M: 'a>(ui: Ui, content: impl Into<El<'a, M>>) -> widget::Scrollable<'a, M> {
    scroll(ui, content).direction(scrollable::Direction::Horizontal(bar().spacing(3)))
}
