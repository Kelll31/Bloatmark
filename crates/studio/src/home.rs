//! Navigation, preferences, offline help and contributor guide.
use crate::{
    App, Dialog, Message, Route, lab,
    preferences::Appearance,
    ui::{self, Kind, Tone, Ui},
};
use bloatmark_community::{awards::TIERS, svg as awards};
use bloatmark_i18n::Lang;
use iced::{
    Alignment, Color, Element, Fill, Length, Padding,
    widget::{
        Column, Row, Space, column, container, mouse_area, opaque, row, rule, scrollable, stack,
    },
};
pub(super) const TOOLS: [Route; 6] = [
    Route::Settings,
    Route::History,
    Route::Diagnostics,
    Route::Methodology,
    Route::Contribute,
    Route::About,
];
const WEBSITE: &str = "https://github.com/Kelll31/Bloatmark";
type View<'a> = Element<'a, Message>;

fn spacer() -> Space {
    Space::new().width(Fill)
}

fn nav<'a>(app: &App, u: Ui) -> View<'a> {
    let compact = u.window < ui::COMPACT_WIDTH;
    let active = if app.route == Route::Report {
        Route::Index
    } else {
        app.route
    };
    let mut group = Row::new()
        .align_y(Alignment::Center)
        .spacing(if compact { 2 } else { 7 });
    for (target, name) in [
        (Route::Index, "list"),
        (Route::Compare, "swap"),
        (Route::Lab, "pc"),
        (Route::Studio, "box"),
        (Route::Msi, "search"),
    ] {
        let on = active == target;
        let color = if on { u.p.text } else { u.p.muted };
        let title = if compact && target == Route::Lab {
            u.t("puff_lab_short")
        } else {
            target.title(u.lang)
        };
        let label = if on { u.bold(title) } else { u.text(title) };
        let content = row![
            u.icon(name, 16., if on { u.p.gold } else { color }),
            label.color(color)
        ]
        .align_y(Alignment::Center)
        .spacing(7);
        let item = u
            .action(container(content).center_y(Fill), Kind::Ghost)
            .padding([0, if compact { 7 } else { 12 }])
            .height(ui::HEADER - 3.)
            .on_press(Message::Go(target));
        let underline = rule::horizontal(2).style(move |theme| rule::Style {
            color: if on { u.p.gold } else { Color::TRANSPARENT },
            ..rule::default(theme)
        });
        group = group.push(column![item, underline].width(Length::Shrink));
    }
    group.into()
}

fn divider<'a>(u: Ui) -> View<'a> {
    container(rule::vertical(1).style(move |t| rule::Style {
        color: u.p.edge,
        ..rule::default(t)
    }))
    .height(20)
    .into()
}
fn header<'a>(app: &App, u: Ui) -> View<'a> {
    let compact = u.window < ui::COMPACT_WIDTH;
    let width = (u.window - 2. * ui::PAD).clamp(1.0, ui::MAX_HEADER);
    let brand = u
        .action(u.logo(), Kind::Ghost)
        .height(38)
        .padding(0)
        .on_press(Message::Go(Route::Index));
    let mut bar = row![
        brand,
        Space::new().width(if compact { 3 } else { 11 }),
        divider(u),
        nav(app, u),
        spacer()
    ]
    .width(width)
    .align_y(Alignment::Center)
    .spacing(if compact { 7 } else { 10 });
    let pilot = app.route.catalog() && app.browser.is_pilot();
    if app.demo() || pilot {
        let label = if pilot {
            u.t("browser_pilot_badge")
        } else {
            "DEMO"
        };
        let tint = if pilot { u.p.blue } else { u.p.gold };
        bar = bar.push(
            container(u.bold(label).size(11).color(tint))
                .padding([2, 6])
                .style(move |_| iced::widget::container::Style {
                    border: iced::Border {
                        color: u.p.edge,
                        width: 1.,
                        radius: 4.into(),
                    },
                    ..Default::default()
                }),
        );
    }
    bar = bar
        .push(
            u.button(u.t("studio_join"), Kind::Ghost)
                .on_press(Message::Go(Route::Contribute)),
        )
        .push(divider(u))
        .push(
            u.button(u.lang.code().to_ascii_uppercase(), Kind::Ghost)
                .on_press(Message::Modal(Some(Dialog::Languages))),
        )
        .push(
            u.action(
                u.icon(if u.dark { "sun" } else { "moon" }, 17., u.p.muted),
                Kind::Ghost,
            )
            .padding(5)
            .on_press(Message::CycleTheme),
        )
        .push(
            u.button("•••", Kind::Ghost)
                .on_press(Message::Modal(Some(Dialog::Menu))),
        );
    column![
        container(bar)
            .center_y(ui::HEADER - 1.)
            .center_x(Fill)
            .style(move |_| u.style(Tone::Raised)),
        u.rule()
    ]
    .into()
}

pub(super) fn view(app: &App) -> View<'_> {
    let u = app.ui();
    let content = match app.route {
        Route::Index | Route::Report | Route::Compare => {
            app.browser.view(u, app.route).map(Message::Browser)
        }
        Route::Studio => app.editor.view(u, app.route).map(Message::Editor),
        Route::Msi => app.msi.view(u).map(Message::Msi),
        Route::Lab => lab::view(&app.lab, u),
        Route::History => lab::history(&app.lab, u),
        Route::Diagnostics => lab::diagnostics(&app.lab, u),
        Route::Components => components(u, app.browser.pilot_available()),
        Route::Settings => settings(app, u),
        Route::Contribute => contribute(u),
        Route::Methodology => method(u, app.browser.pilot_available()),
        Route::About => about(u, app.browser.pilot_available()),
    };
    let shade = iced::widget::container::Style {
        background: Some(
            Color {
                a: if u.dark { 0.65 } else { 0.35 },
                ..u.p.ink
            }
            .into(),
        ),
        ..Default::default()
    };
    let head: View<'_> = if app.page_modal() {
        // Retain visual context while preventing pointer delivery to navigation.
        stack![
            header(app, u),
            opaque(
                container(Space::new())
                    .width(Fill)
                    .height(Ui::header_height(u.window))
                    .style(move |_| shade)
            )
        ]
        .into()
    } else {
        header(app, u)
    };
    let mut surface = container(container(content).width(u.width).height(Fill))
        .center_x(Fill)
        .height(Fill);
    if app.page_modal() {
        surface = surface.style(move |_| shade);
    }
    let main = column![head, surface].width(Fill).height(Fill);
    let base = container(container(main).height(app.size.height).width(Fill))
        .style(move |_| u.style(Tone::Base))
        .width(Fill)
        .height(Fill);
    // The layers keep their number, or widgets of the page would forget where
    // they were scrolled to and what is typed in them.
    let above: View<'_> = if let Some(dialog) = app.dialog {
        let shade = mouse_area(container(Space::new()).width(Fill).height(Fill).style(|_| {
            iced::widget::container::Style {
                background: Some(Color::from_rgba(0., 0., 0., 0.46).into()),
                ..Default::default()
            }
        }))
        .on_press(Message::Modal(None));
        let panel = modal(u, dialog, app.dialog_focus);
        stack![opaque(shade), panel].into()
    } else if let Some(key) = app.notice {
        let toast = container(
            row![
                u.text(u.t(key)).size(14),
                u.action(u.icon("close", 16., u.p.text), Kind::Ghost)
                    .on_press(Message::Clear)
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .style(move |_| u.style(Tone::Panel))
        .padding([4, 14]);
        container(opaque(toast))
            .padding(18)
            .align_bottom(Fill)
            .center_x(Fill)
            .into()
    } else {
        Space::new().into()
    };
    stack![base, above].into()
}

fn modal(u: Ui, dialog: Dialog, focus: usize) -> View<'static> {
    let title = u.t(match dialog {
        Dialog::Menu => "puff_menu",
        Dialog::Languages => "puff_lang",
        Dialog::Discard => "puff_discard",
        Dialog::Busy => "puff_lab",
    });
    let mut items = column![
        row![
            u.heading(title).width(Fill),
            u.action(u.icon("close", 16., u.p.text), Kind::Ghost)
                .on_press(Message::Modal(None))
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        u.rule()
    ]
    .spacing(5);
    let kind = |i| {
        if focus == i {
            Kind::Selected
        } else {
            Kind::Ghost
        }
    };
    match dialog {
        Dialog::Menu => {
            for (i, route) in TOOLS.into_iter().enumerate() {
                let icon = ICONS[i];
                items = items.push(
                    u.action(
                        row![
                            u.icon(icon, 16., if focus == i { u.p.blue } else { u.p.muted }),
                            u.bold(route.title(u.lang)).width(Fill),
                            u.mono((i + 1).to_string()).color(u.p.muted)
                        ]
                        .align_y(Alignment::Center)
                        .spacing(10),
                        kind(i),
                    )
                    .height(34)
                    .width(Fill)
                    .padding([5, 9])
                    .on_press(Message::Go(route)),
                );
            }
        }
        Dialog::Languages => {
            for (i, &lang) in Lang::all().iter().enumerate() {
                let mut line = row![u.bold(lang.native()).width(Fill)]
                    .align_y(Alignment::Center)
                    .spacing(10);
                if lang == u.lang {
                    line = line.push(u.icon("tick", 15., u.p.sea));
                }
                items = items.push(
                    u.action(
                        line.push(u.mono(lang.code().to_ascii_uppercase()))
                            .push(u.mono((i + 1).to_string()).color(u.p.muted)),
                        kind(i),
                    )
                    .height(34)
                    .padding([5, 9])
                    .width(Fill)
                    .on_press(Message::Language(lang)),
                );
            }
        }
        Dialog::Discard => {
            items = items
                .push(u.text(u.t("puff_discard_hint")))
                .push(Space::new().height(8))
                .push(
                    row![
                        u.button(
                            u.t("puff_stay"),
                            if focus == 0 {
                                Kind::Primary
                            } else {
                                Kind::Secondary
                            }
                        )
                        .on_press(Message::Modal(None)),
                        u.button(
                            u.t("puff_quit"),
                            if focus == 1 {
                                Kind::Selected
                            } else {
                                Kind::Danger
                            }
                        )
                        .on_press(Message::Quit)
                    ]
                    .spacing(10),
                );
        }
        Dialog::Busy => {
            items = items.push(u.text(u.t("puff_busy"))).push(
                u.button(u.t("puff_close"), Kind::Primary)
                    .on_press(Message::Modal(None)),
            );
        }
    }
    let is_menu = matches!(dialog, Dialog::Menu | Dialog::Languages);
    let panel = container(items.width(Fill))
        .id(ui::DIALOG)
        .padding(if is_menu { 12 } else { 18 })
        .width(if is_menu { 310 } else { 460 })
        .style(move |_| u.style(Tone::Panel));
    if is_menu {
        let gap = (u.window - ui::MAX_HEADER).max(2. * ui::PAD) * 0.5;
        let right = if dialog == Dialog::Languages {
            gap + 68.
        } else {
            gap
        };
        container(opaque(panel))
            .padding(Padding {
                right,
                top: ui::HEADER + 2.,
                ..Default::default()
            })
            .align_right(Fill)
            .into()
    } else {
        container(opaque(panel)).center(Fill).into()
    }
}
const ICONS: [&str; 6] = ["list", "notes", "pc", "tide", "mail", "info"];
pub(super) fn page<'a>(u: Ui, route: Route, body: Column<'a, Message>) -> View<'a> {
    let mut side = column![
        container(
            u.bold(u.t("puff_tools").to_uppercase())
                .size(11)
                .color(u.p.muted)
        )
        .padding([7, 9])
    ]
    .spacing(3);
    for (i, target) in TOOLS.into_iter().enumerate() {
        let active = target == route;
        let text = if active {
            u.bold(target.title(u.lang))
        } else {
            u.text(target.title(u.lang))
        };
        let item = row![
            u.icon(ICONS[i], 16., if active { u.p.blue } else { u.p.muted }),
            text.width(Fill)
        ]
        .spacing(9)
        .align_y(Alignment::Center);
        side = side.push(
            u.action(item, if active { Kind::Selected } else { Kind::Ghost })
                .padding([6, 9])
                .height(32)
                .width(Fill)
                .on_press(Message::Go(target)),
        );
        if i == 2 {
            side = side
                .push(Space::new().height(4))
                .push(u.rule())
                .push(Space::new().height(4));
        }
    }
    let back = u
        .action(
            row![
                u.text(u.t("puff_back")),
                spacer(),
                u.mono("Esc").color(u.p.muted).size(12)
            ]
            .align_y(Alignment::Center),
            Kind::Ghost,
        )
        .padding([4, 9])
        .width(Fill)
        .on_press(Message::Back);
    let nav = container(
        side.push(Space::new().height(Fill))
            .push(u.rule())
            .push(back),
    )
    .width(213)
    .padding(Padding {
        top: 15.,
        bottom: 10.,
        right: 14.,
        left: 0.,
    });
    let divider = rule::vertical(1).style(move |t| rule::Style {
        color: u.p.line,
        ..rule::default(t)
    });
    let title = if route == Route::Contribute {
        u.t("studio_join_title")
    } else {
        route.title(u.lang)
    };
    let title = container(u.title(title)).center_y(57);
    let contents = column![title, u.rule(), Space::new().height(16), body];
    let detail = container(contents)
        .width(Fill)
        .max_width(1180)
        .padding(Padding {
            left: 23.,
            right: 16.,
            bottom: 28.,
            top: 0.,
        });
    row![nav, divider, scrollable(detail).width(Fill).height(Fill)]
        .height(Fill)
        .width(Fill)
        .into()
}

fn setting(u: Ui, label: &str, control: impl Into<View<'static>>) -> View<'static> {
    row![u.bold(label).width(162), control.into()]
        .align_y(Alignment::Center)
        .spacing(12)
        .into()
}
fn settings(app: &App, u: Ui) -> View<'static> {
    let mut languages = Row::new().spacing(5);
    for &lang in Lang::all() {
        languages = languages.push(
            u.button(
                lang.native(),
                if u.lang == lang {
                    Kind::Selected
                } else {
                    Kind::Ghost
                },
            )
            .on_press(Message::Language(lang)),
        );
    }
    let mut themes = Row::new().spacing(5);
    for (mode, key) in [
        (Appearance::System, "puff_system"),
        (Appearance::Dark, "puff_dark"),
        (Appearance::Light, "puff_light"),
    ] {
        themes = themes.push(
            u.button(
                u.t(key),
                if mode == app.appearance.theme {
                    Kind::Selected
                } else {
                    Kind::Ghost
                },
            )
            .on_press(Message::SetTheme(mode)),
        );
    }
    let motion = app.appearance.reduced;
    let movement = row![
        u.button(
            u.t("puff_motion_on"),
            if !motion { Kind::Selected } else { Kind::Ghost }
        )
        .on_press(Message::Motion(false)),
        u.button(
            u.t("puff_motion_off"),
            if motion { Kind::Selected } else { Kind::Ghost }
        )
        .on_press(Message::Motion(true)),
    ]
    .spacing(5);
    let mut body = column![
        u.text(u.t("puff_settings_hint")).color(u.p.muted),
        Space::new().height(3),
        setting(u, u.t("puff_lang"), languages),
        u.rule(),
        setting(u, u.t("puff_theme"), themes),
        u.rule(),
        setting(u, u.t("puff_motion"), movement),
        u.text(u.t("puff_motion_tip")).size(12).color(u.p.muted),
        Space::new().height(8),
        u.heading(u.t("puff_shortcut")),
        u.rule()
    ]
    .spacing(9);
    for (keys, key) in [
        ("Alt+1  2  3  4", "puff_shortcut_main"),
        ("Alt+M   Alt+L   Alt+T", "puff_shortcut_menu"),
        ("F1   Ctrl+,   Esc", "puff_shortcut_extra"),
        ("/   Ctrl+O", "puff_shortcut_search"),
        ("↑ ↓   Space   Enter", "puff_shortcut_lab"),
    ] {
        body = body.push(
            row![
                u.mono(keys).width(195).color(u.p.blue),
                u.text(u.t(key)).width(Fill)
            ]
            .spacing(10),
        );
    }
    page(u, Route::Settings, body)
}
fn method(u: Ui, pilot: bool) -> View<'static> {
    let mut body = column![u.text(u.t("puff_methods_note")).color(u.p.muted)].spacing(16);
    if pilot {
        body = body.push(
            row![
                u.heading("7-Zip"),
                u.mono(bloatmark_core::pilot::METHOD).color(u.p.blue),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
        for (title, description) in [
            ("browser_pilot_setup_title", "browser_pilot_setup"),
            ("browser_pilot_launch_title", "report_pilot_launch"),
            ("browser_pilot_idle_title", "browser_pilot_idle"),
            ("browser_pilot_disk_title", "browser_pilot_disk"),
            ("browser_pilot_comparison_title", "browser_pilot_summary"),
            ("browser_pilot_limits_title", "browser_pilot_limits"),
        ] {
            body = body.push(u.rule()).push(
                row![
                    u.bold(u.t(title)).width(240),
                    u.text(u.t(description)).width(Fill),
                ]
                .spacing(12),
            );
        }
        body = body.push(u.rule()).push(
            row![u.heading(u.t("puff_lab")), u.mono("lab-v1").color(u.p.blue),]
                .spacing(12)
                .align_y(Alignment::Center),
        );
    }
    for (i, (title, details)) in [
        ("puff_measure_title", "puff_measure_text"),
        ("puff_memory_title", "puff_memory_text"),
        ("puff_stat_title", "puff_stat_text"),
        ("puff_trust_title", "puff_trust_text"),
    ]
    .into_iter()
    .enumerate()
    {
        body = body.push(u.rule()).push(
            row![
                u.mono(format!("0{}", i + 1)).color(u.p.blue).width(26),
                u.bold(u.t(title)).width(202),
                u.text(u.t(details)).width(Fill)
            ]
            .spacing(12),
        );
    }
    page(
        u,
        Route::Methodology,
        body.push(u.rule())
            .push(u.text(u.t("puff_units")).color(u.p.muted)),
    )
}
fn pilot_action(u: Ui, available: bool) -> View<'static> {
    if available {
        u.button(u.t("browser_pilot_open"), Kind::Primary)
            .on_press(Message::ComparePilot)
            .into()
    } else {
        u.text(u.t("browser_pilot_pending"))
            .size(12)
            .color(u.p.muted)
            .into()
    }
}

fn components(u: Ui, pilot: bool) -> View<'static> {
    let mut states = Row::new().spacing(6);
    for value in [
        None,
        Some(0.),
        Some(32.),
        Some(128.),
        Some(512.),
        Some(2048.),
        Some(8192.),
    ] {
        let text = value
            .map(|v| format!("{v} MiB"))
            .unwrap_or_else(|| "—".to_owned());
        let img: View<'_> = if value.is_some() {
            u.fugu(value, 96.).into()
        } else {
            u.text("—").color(u.p.muted).into()
        };
        states = states.push(
            column![
                container(img).center_x(Fill).center_y(82),
                u.mono(text).size(12)
            ]
            .align_x(Alignment::Center)
            .width(Fill),
        );
    }
    let mut swatches = Row::new().spacing(6);
    let p = u.p;
    for (name, tint) in [
        ("text", p.text),
        ("muted", p.muted),
        ("edge", p.edge),
        ("selected", p.selected),
        ("blue", p.blue),
        ("sea", p.sea),
        ("gold", p.gold),
        ("coral", p.coral),
    ] {
        let strip = container(Space::new())
            .width(Fill)
            .height(12)
            .style(move |_| iced::widget::container::Style {
                background: Some(tint.into()),
                ..Default::default()
            });
        swatches = swatches.push(
            column![strip, u.mono(name).size(12).color(p.muted)]
                .width(Fill)
                .spacing(5),
        );
    }
    let actions = row![
        pilot_action(u, pilot),
        u.button(u.t("puff_settings"), Kind::Secondary)
            .on_press(Message::Go(Route::Settings)),
        u.button(u.t("puff_lang"), Kind::Ghost)
            .on_press(Message::Modal(Some(Dialog::Languages))),
        u.button(u.t("puff_theme"), Kind::Link)
            .on_press(Message::CycleTheme),
        u.button(u.t("puff_back"), Kind::Ghost)
            .on_press(Message::Back),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let body = column![
        u.heading(u.t("puff_samples")),
        u.text(u.t("puff_scale_rule")).color(p.muted),
        states,
        u.rule(),
        u.heading(u.t("puff_tokens")),
        swatches,
        u.rule(),
        u.heading(u.t("puff_controls")),
        row![
            u.bold("Inter 700"),
            u.text("Inter 400"),
            u.mono("DM Mono   12 345,67 MiB").color(p.blue)
        ]
        .spacing(20),
        actions
    ]
    .spacing(12);
    page(u, Route::Components, body)
}

fn about(u: Ui, pilot: bool) -> View<'static> {
    let body = column![
        row![
            u.logo(),
            u.mono(format!(
                "v{}    ·    {}",
                env!("CARGO_PKG_VERSION"),
                u.t("puff_platform")
            ))
            .color(u.p.muted)
        ]
        .spacing(16)
        .align_y(Alignment::Center),
        u.heading(u.t("puff_what")),
        u.text(u.t("puff_privacy")).color(u.p.muted),
        row![
            pilot_action(u, pilot),
            u.button(u.t("studio_join"), Kind::Secondary)
                .on_press(Message::Go(Route::Contribute)),
            u.button(u.t("puff_method"), Kind::Secondary)
                .on_press(Message::Go(Route::Methodology))
        ]
        .spacing(9),
        u.rule(),
        row![
            u.bold(u.t("puff_font_credit")).width(160),
            u.mono("Inter   ·   DM Mono"),
            spacer(),
            u.button(u.t("puff_components"), Kind::Link)
                .on_press(Message::Go(Route::Components))
        ]
        .align_y(Alignment::Center)
        .spacing(8),
        u.text(u.t("puff_copyright")).color(u.p.muted),
        u.rule(),
        row![
            u.mono(WEBSITE).color(u.p.muted),
            u.button(u.t("puff_access_link"), Kind::Link)
                .on_press(Message::Copy(WEBSITE.to_owned())),
            spacer(),
            u.button(u.t("puff_copy_license"), Kind::Link)
                .on_press(Message::Copy(include_str!("../../../LICENSE").to_owned()))
        ]
        .spacing(10)
        .align_y(Alignment::Center)
    ]
    .spacing(14);
    page(u, Route::About, body)
}
fn guide(lang: Lang) -> String {
    let file = lang.t("studio_join_guide_file");
    let file = if file == format!("CONTRIBUTING.{}.md", lang.code()) {
        file
    } else {
        "CONTRIBUTING.md"
    };
    format!("{WEBSITE}/blob/HEAD/{file}")
}
fn contribute(u: Ui) -> View<'static> {
    let mut body = column![u.heading(u.t("puff_participate"))].spacing(12);
    for (title, details) in [
        ("studio_join_nocode", "studio_join_issue_tip"),
        ("studio_join_translations", "studio_join_translation_tip"),
        ("studio_join_rust", "studio_join_rust_tip"),
    ] {
        body = body
            .push(u.rule())
            .push(column![u.bold(u.t(title)), u.text(u.t(details)).color(u.p.muted)].spacing(4));
    }
    body = body
        .push(
            u.button(u.t("studio_join_guide"), Kind::Primary)
                .on_press(Message::Copy(guide(u.lang))),
        )
        .push(
            u.button(u.t("studio_join_issue"), Kind::Link)
                .on_press(Message::Copy(format!("{WEBSITE}/issues/new/choose"))),
        );
    let mut levels = column![u.heading(u.t("puff_levels"))].spacing(5);
    for tier in TIERS {
        let number = if tier.threshold > 0 {
            format!("{}+ PR", tier.threshold)
        } else {
            "IDEA".to_owned()
        };
        let title = awards::title(tier);
        levels = levels.push(u.rule()).push(
            container(
                row![
                    u.mono(number).size(12).width(78).color(u.p.gold),
                    u.bold(title)
                ]
                .align_y(Alignment::Center)
                .spacing(4),
            )
            .center_y(25),
        );
    }
    levels = levels.push(u.text(u.t("puff_idea")).color(u.p.muted).size(12));
    let content = row![
        body.width(Length::FillPortion(56)),
        levels.width(Length::FillPortion(44))
    ]
    .spacing(28);
    let footer = column![
        content,
        Space::new().height(8),
        u.rule(),
        u.heading(u.t("puff_profile")),
        u.text(u.t("studio_join_markdown")),
        u.text(u.t("studio_join_award")).color(u.p.muted)
    ]
    .spacing(10);
    page(u, Route::Contribute, footer)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_checked_in_contributor_guides_are_offered() {
        for lang in Lang::all() {
            let url = guide(*lang);
            assert!(url.starts_with(WEBSITE));
            let name = url.rsplit('/').next().unwrap();
            assert!(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../..")
                    .join(name)
                    .is_file()
            );
        }
    }
}
