use super::{Focus, Message, Notice, State, View, Workspace};
use crate::ui::{INTER, Kind, Ui};
use iced::{
    Background, Border, Color, Fill, Length,
    widget::{
        button, column, container, overlay::menu, pick_list, row, scrollable, sensor, space, svg,
        text, text_input,
    },
};

pub(super) fn badge(ui: Ui, value: impl Into<String>) -> View<'static> {
    container(ui.mono(value).color(ui.p.muted).size(12))
        .padding([3, 8])
        .style(move |_| container::Style {
            border: Border {
                width: 1.,
                color: ui.p.edge,
                radius: 4.into(),
            },
            ..Default::default()
        })
        .into()
}

pub(super) fn app_mark(ui: Ui, size: f32, pilot: bool) -> View<'static> {
    if !pilot {
        return ui.app_mark(size);
    }
    container(ui.icon("box", size * 0.73, ui.p.blue))
        .center_x(size)
        .center_y(size)
        .style(move |_| container::Style {
            background: Some(Background::Color(ui.p.blue.scale_alpha(0.13))),
            border: Border {
                radius: (size * 0.22).into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

pub(super) fn ring(ui: Ui, focus: bool, radius: f32) -> Border {
    Border {
        width: if focus { 2. } else { 0. },
        color: ui.p.blue,
        radius: radius.into(),
    }
}

pub(super) fn styled(
    ui: Ui,
    kind: Kind,
    focus: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let mut style = ui.button_style(kind, status);
        if focus {
            style.border = ring(ui, true, 5.);
        }
        style
    }
}

pub(super) fn icon_action(
    ui: Ui,
    icon: &str,
    label: &str,
    kind: Kind,
    focus: bool,
) -> iced::widget::Button<'static, Message> {
    let icon = ui.icon(
        icon,
        15.,
        if kind == Kind::Primary {
            ui.p.ink
        } else {
            ui.p.text
        },
    );
    let group = row![icon, ui.bold(label).size(13)]
        .align_y(iced::Center)
        .spacing(7);
    ui.action(
        container(group).center_y(Fill).center_x(Length::Shrink),
        kind,
    )
    .padding([3, 10])
    .style(styled(ui, kind, focus))
}

pub(super) fn tag(ui: Ui, value: impl Into<String>, color: Color) -> View<'static> {
    container(ui.bold(value).color(color).size(11))
        .padding([2, 6])
        .style(move |_| container::Style {
            background: Some(Background::Color(color.scale_alpha(0.10))),
            border: Border {
                radius: 4.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

pub(super) fn band(ui: Ui) -> container::Style {
    container::Style {
        background: Some(Background::Color(ui.p.raised)),
        ..Default::default()
    }
}

pub(super) fn compact(ui: Ui) -> bool {
    ui.height < 660. || ui.width < 1160.
}

pub(super) fn row_style(
    ui: Ui,
    active: bool,
    focus: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let mut style = ui.button_style(Kind::Ghost, status);
        if active && status == button::Status::Active {
            style.background = Some(Background::Color(ui.p.selected));
        }
        style.border = ring(ui, focus, 0.);
        style
    }
}

pub(super) fn meter(
    ui: Ui,
    scale: super::model::Scale,
    amount: f64,
    chosen: bool,
) -> View<'static> {
    let ratio = scale.ratio(amount);
    if !scale.signed {
        return track(ui, ratio, chosen, false);
    }
    let zero = container(space())
        .height(9)
        .width(1)
        .style(move |_| container::Style {
            background: Some(Background::Color(ui.p.muted)),
            ..Default::default()
        });
    row![
        track(ui, -ratio, chosen, true),
        zero,
        track(ui, ratio, chosen, false)
    ]
    .width(Fill)
    .align_y(iced::Center)
    .into()
}

fn track(ui: Ui, fraction: f64, chosen: bool, mirrored: bool) -> View<'static> {
    let width = (fraction.clamp(0., 1.) * 10000.).round() as u16;
    let mut row = row![].height(5);
    if width < 10000 && mirrored {
        row = row.push(space().width(Length::FillPortion(10000 - width)));
    }
    if width > 0 {
        row = row.push(
            container(space())
                .width(Length::FillPortion(width))
                .height(5)
                .style(move |_| container::Style {
                    background: Some(Background::Color(if chosen {
                        ui.p.gold
                    } else {
                        ui.p.blue
                    })),
                    border: Border {
                        radius: 3.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
        );
    }
    if width < 10000 && !mirrored {
        row = row.push(space().width(Length::FillPortion(10000 - width)));
    }
    container(row)
        .width(Fill)
        .height(5)
        .style(move |_| container::Style {
            background: Some(Background::Color(ui.p.bar)),
            border: Border {
                radius: 3.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

#[derive(Clone, PartialEq)]
struct Item<T>(T, String);
impl<T> std::fmt::Display for Item<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

pub(crate) fn picker<T: Clone + PartialEq + 'static, M: Clone + 'static>(
    ui: Ui,
    options: Vec<(T, String)>,
    selected: T,
    on_selected: impl Fn(T) -> M + 'static,
    width: Length,
    focused: bool,
) -> iced::Element<'static, M> {
    let options = options
        .into_iter()
        .map(|(v, s)| Item(v, s))
        .collect::<Vec<_>>();
    let selected = options.iter().find(|item| item.0 == selected).cloned();
    pick_list(options, selected, move |choice| on_selected(choice.0))
        .font(INTER)
        .text_size(13)
        .text_line_height(text::LineHeight::Absolute(iced::Pixels(18.)))
        .text_shaping(text::Shaping::Advanced)
        .padding([7, 9])
        .menu_height(272)
        .width(width)
        .style(move |_, status| pick_list::Style {
            text_color: ui.p.text,
            placeholder_color: ui.p.muted,
            handle_color: ui.p.muted,
            background: Background::Color(if status == pick_list::Status::Active {
                ui.p.bg
            } else {
                ui.p.raised
            }),
            border: if focused {
                ring(ui, true, 5.)
            } else {
                Border {
                    color: ui.p.edge,
                    width: 1.,
                    radius: 5.into(),
                }
            },
        })
        .menu_style(move |_| menu::Style {
            text_color: ui.p.text,
            selected_text_color: ui.p.blue,
            background: Background::Color(ui.p.raised),
            selected_background: Background::Color(ui.p.selected),
            border: Border {
                color: ui.p.edge,
                width: 1.,
                radius: 7.into(),
            },
            shadow: Default::default(),
        })
        .into()
}

pub(super) fn input(
    ui: Ui,
    value: &str,
    modal: bool,
    focused: bool,
    submit: Option<Message>,
) -> View<'static> {
    let mut field = text_input(ui.t("browser_search"), value)
        .id(if modal {
            super::SELECT_QUERY
        } else {
            super::QUERY
        })
        .font(INTER)
        .size(13)
        .padding([4, 3])
        .on_input(if modal {
            Message::SideFilter
        } else {
            Message::Search
        })
        .on_submit_maybe(submit)
        .style(move |_, status| text_input::Style {
            background: Background::Color(Color::TRANSPARENT),
            border: ring(
                ui,
                !focused && matches!(status, text_input::Status::Focused { .. }),
                4.,
            ),
            icon: ui.p.muted,
            value: ui.p.text,
            placeholder: ui.p.muted,
            selection: ui.p.edge,
        });
    field = field.width(Fill);
    let mut line = row![ui.icon("search", 15., ui.p.muted), field]
        .align_y(iced::Center)
        .spacing(8);
    if !modal && !value.is_empty() {
        line = line.push(
            ui.action(ui.icon("close", 16., ui.p.text), Kind::Ghost)
                .on_press(Message::Search(String::new()))
                .height(26)
                .padding(4),
        );
    } else if !modal {
        line = line.push(badge(ui, "/"));
    }
    container(line)
        .width(Fill)
        .center_y(32)
        .padding([0, 9])
        .style(move |_| container::Style {
            border: Border {
                color: if focused { ui.p.blue } else { ui.p.edge },
                width: if focused { 2. } else { 1. },
                radius: 5.into(),
            },
            ..Default::default()
        })
        .into()
}

pub(super) fn scroll<'a>(
    ui: Ui,
    content: impl Into<View<'a>>,
) -> scrollable::Scrollable<'a, Message> {
    let w = 5;
    let bar = scrollable::Scrollbar::new()
        .width(w)
        .scroller_width(w)
        .spacing(w);
    scrollable(content)
        .direction(scrollable::Direction::Vertical(bar))
        .style(move |theme, status| {
            let mut s = scrollable::default(theme, status);
            s.vertical_rail.background = None;
            s.vertical_rail.scroller.background =
                Background::Color(if matches!(status, scrollable::Status::Active { .. }) {
                    ui.p.edge
                } else {
                    ui.p.control
                });
            s
        })
}

impl State {
    pub(super) fn fish(&self, ui: Ui, slot: usize, mib: f64, width: f32) -> View<'static> {
        let tween = &self.motion[slot];
        let image: View<'static> = if tween.is_active(ui.seconds) && !ui.reduced_motion {
            let frame = tween.frame(ui.seconds, false);
            svg(svg::Handle::from_memory(frame.into_bytes()))
                .width(width)
                .height(width * 380. / 460.)
                .into()
        } else {
            ui.fugu(Some(mib), width).into()
        };
        sensor(image)
            .key(slot)
            .on_show(move |_| Message::InView(slot, true))
            .on_hide(Message::InView(slot, false))
            .into()
    }

    pub(super) fn provenance(&self, ui: Ui) -> &'static str {
        ui.t(match self.workspace {
            Workspace::Local => "report_local_tag",
            Workspace::Cedar => "report_demo_data",
            Workspace::Pilot => "browser_pilot_source",
        })
    }

    pub(super) fn banner(&self, ui: Ui) -> View<'static> {
        let (text, action, warning) = if self.reading {
            (
                ui.t("browser_reading").to_owned(),
                Some(("studio_cancel", Message::StopLoad)),
                false,
            )
        } else if self.writing {
            (ui.t("browser_writing").to_owned(), None, false)
        } else {
            match self.notice.as_ref() {
                Some(Notice::LoadFailed) => (
                    ui.t("studio_index_load_error").to_owned(),
                    self.loader.map(|_| ("browser_retry", Message::Load(None))),
                    true,
                ),
                Some(Notice::ExportFailed) => (
                    ui.t("browser_failed").to_owned(),
                    Some(("browser_retry", Message::Export)),
                    true,
                ),
                Some(Notice::Saved(name)) => (
                    ui.lang.render("browser_saved", &[("file", name)]),
                    None,
                    false,
                ),
                Some(Notice::Copied) => (ui.t("browser_copied").to_owned(), None, false),
                None => return space().height(0).into(),
            }
        };
        let mut line = row![ui.text(text).size(13).width(Fill).color(if warning {
            ui.p.coral
        } else {
            ui.p.sea
        })]
        .align_y(iced::Center)
        .spacing(8);
        if let Some((label, message)) = action {
            line = line.push(
                ui.button(ui.t(label), Kind::Ghost)
                    .style(styled(ui, Kind::Ghost, self.focus == Focus::Retry))
                    .on_press(message),
            );
        }
        if !self.writing && !self.reading {
            line = line.push(
                ui.action(ui.icon("close", 18., ui.p.text), Kind::Ghost)
                    .style(styled(ui, Kind::Ghost, self.focus == Focus::Dismiss))
                    .on_press(Message::Dismiss),
            );
        }
        column![container(line).padding([4, 0]).width(Fill), ui.rule()].into()
    }

    pub(super) fn empty(&self, ui: Ui, pair: bool) -> View<'static> {
        if !pair {
            return self.starting_point(ui);
        }
        let back = ui
            .button(ui.t("browser_back"), Kind::Primary)
            .style(styled(ui, Kind::Primary, self.focus == Focus::Back))
            .on_press(Message::Route(crate::Route::Index));
        let mut actions = row![back].spacing(8);
        if self.workspace_target() == Some(Workspace::Pilot) {
            actions = actions.push(
                ui.button(ui.t("browser_pilot_open"), Kind::Ghost)
                    .style(styled(ui, Kind::Ghost, self.focus == Focus::Workspace))
                    .on_press(Message::Workspace(Workspace::Pilot)),
            );
        }
        let content = column![
            ui.title(ui.t("browser_compare")),
            ui.rule(),
            ui.heading(ui.t("browser_select_pair")),
            ui.text(ui.t("browser_index_hint")).color(ui.p.muted),
            actions,
        ]
        .spacing(14)
        .width(Fill);
        container(content).width(Fill).padding([14, 0]).into()
    }
}
