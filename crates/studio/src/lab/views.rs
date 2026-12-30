//! The selected stage owns the detail pane. A replay advances the selection
//! until the operator explicitly inspects another stage.
use super::{Lab, Message as Action, Pick, STEPS, Stage, elapsed};
use crate::{
    Message, Route, home,
    ui::{Kind, Tone, Ui},
};
use bloatmark_core::{Metric, Status, summarize};
use iced::{
    Alignment, Color, Element, Fill, Length, Padding,
    widget::{Column, Space, column, container, progress_bar, row, rule, scrollable},
};
type View = Element<'static, Message>;

fn event(action: Action) -> Message {
    Message::Lab(action)
}
fn selection(u: Ui, text: &str, active: bool, enabled: bool, msg: Action) -> View {
    u.button(text, if active { Kind::Selected } else { Kind::Ghost })
        .height(30)
        .padding([4, 10])
        .on_press_maybe(enabled.then_some(event(msg)))
        .into()
}
fn label(u: Ui, text: &str) -> iced::widget::Text<'static> {
    u.bold(text).size(12).color(u.p.muted)
}
fn number(u: Ui, text: impl Into<String>, w: f32) -> iced::widget::Text<'static> {
    u.mono(text).align_x(iced::Right).width(w)
}
fn pair(u: Ui, key: &str, v: impl Into<String>, color: Color) -> View {
    row![
        u.text(key).color(u.p.muted).width(Fill),
        u.mono(v).color(color)
    ]
    .align_y(Alignment::Center)
    .spacing(10)
    .into()
}
fn color(u: Ui, stage: Stage) -> Color {
    match stage {
        Stage::Done => u.p.sea,
        Stage::Failed | Stage::Partial => u.p.coral,
        Stage::Ready => u.p.muted,
        _ => u.p.gold,
    }
}

pub(crate) fn view(lab: &Lab, u: Ui) -> View {
    let active = lab.stage.active();
    let top = row![
        u.title(u.t("puff_lab")),
        Space::new().width(10),
        selection(u, "DEMO", !lab.real, !active, Action::Mode(false)),
        selection(u, u.t("puff_real"), lab.real, !active, Action::Mode(true)),
        Space::new().width(Fill),
        u.button(u.t("puff_diagnostics"), Kind::Ghost)
            .on_press(Message::Go(Route::Diagnostics)),
        u.button(u.t("puff_history"), Kind::Ghost)
            .on_press(Message::Go(Route::History)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    let main = if lab.is_demo() {
        simulation(lab, u)
    } else {
        real(lab, u)
    };
    let note = u.t(if lab.is_demo() {
        "puff_demo_hint"
    } else {
        "puff_start_hint"
    });
    let summary = if lab.real && lab.stage == Stage::Ready {
        if lab.ready() {
            "puff_ready"
        } else {
            "puff_paused"
        }
    } else {
        lab.stage.key(!lab.real)
    };
    let info = row![
        u.icon("info", 14., u.p.muted),
        u.text(note).size(12).color(u.p.muted).width(Fill),
        u.bold(u.t(summary)).size(12).color(color(u, lab.stage)),
        u.mono(elapsed(lab.elapsed)).size(12).color(u.p.muted)
    ]
    .align_y(Alignment::Center)
    .spacing(9);
    column![
        container(top).center_y(57).width(Fill),
        u.rule(),
        main,
        u.rule(),
        container(info).center_y(32).width(Fill)
    ]
    .width(Fill)
    .height(Fill)
    .into()
}
fn split(u: Ui, left: Column<'static, Message>, right: Column<'static, Message>) -> View {
    let pad = if u.window < 1240. { 13. } else { 18. };
    let side = (u.width * 0.34).clamp(345., 520.);
    let item = |body: Column<'static, Message>| {
        scrollable(
            container(body)
                .padding(Padding {
                    top: if u.height < 650. { 9. } else { 15. },
                    right: pad,
                    bottom: 10.,
                    left: 0.,
                })
                .width(Fill),
        )
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new().width(5).scroller_width(5),
        ))
        .height(Fill)
        .width(Fill)
    };
    let sep = rule::vertical(1).style(move |t| rule::Style {
        color: u.p.line,
        ..rule::default(t)
    });
    row![
        container(item(left)).width(Fill),
        sep,
        container(item(right)).width(side).padding(Padding {
            left: pad,
            ..Default::default()
        })
    ]
    .width(Fill)
    .height(Fill)
    .into()
}
fn simulation(lab: &Lab, u: Ui) -> View {
    let busy = lab.stage.active();
    let name = if busy {
        "puff_cancel"
    } else if lab.stage == Stage::Ready {
        "puff_demo_run"
    } else {
        "puff_replay"
    };
    let start = u
        .action(
            row![
                u.icon(
                    if busy { "close" } else { "play" },
                    15.,
                    if busy || lab.stage == Stage::Done {
                        u.p.text
                    } else {
                        u.p.ink
                    }
                ),
                u.bold(u.t(name))
            ]
            .spacing(7)
            .align_y(Alignment::Center),
            if busy { Kind::Secondary } else { Kind::Primary },
        )
        .on_press_maybe((lab.stage != Stage::Stopping).then_some(event(Action::ToggleDemo)));
    let mut title = row![
        u.app_mark(30.),
        u.heading("Cedar"),
        selection(u, "1.0.0", !lab.newer, !busy, Action::Release(false)),
        selection(u, "1.1.0", lab.newer, !busy, Action::Release(true)),
        Space::new().width(Fill)
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if lab.stage == Stage::Done {
        title = title.push(
            u.button(u.t("puff_report_open"), Kind::Primary)
                .on_press(event(Action::Report(lab.newer))),
        );
    }
    title = title.push(if lab.stage == Stage::Done {
        start.style(move |_, s| u.button_style(Kind::Secondary, s))
    } else {
        start
    });
    let env = &lab.series().environment;
    let context = format!(
        "{}   /   {}   /   {}   /   {}",
        env.os_build, env.arch, env.lab_profile, env.scenario_id
    );
    let mut list = column![
        title,
        Space::new().height(9),
        u.mono(context).color(u.p.muted).size(12),
        Space::new().height(15),
        phases(lab, u),
        Space::new().height(19),
        row![
            u.heading(u.t("puff_pairs")),
            u.mono(lab.series().runs.len().to_string()).color(u.p.muted)
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        Space::new().height(10)
    ];
    let headings = row![
        label(u, u.t("report_trial")).width(Fill),
        label(u, u.t("puff_control")).width(Fill),
        label(u, u.t("puff_result"))
            .width(Length::FillPortion(1))
            .align_x(iced::Right)
    ]
    .spacing(10);
    list = list.push(band(u, headings));
    for trial in &lab.series().runs {
        let complete = trial.status == Status::Complete && trial.issues.is_empty();
        let data = row![
            u.mono(&trial.run_id).width(Fill),
            u.mono(&trial.baseline_id).color(u.p.muted).width(Fill),
            u.text(u.t(if complete {
                "status_complete"
            } else {
                "status_incomplete"
            }))
            .color(if complete { u.p.sea } else { u.p.gold })
            .width(Fill)
            .align_x(iced::Right)
        ]
        .spacing(10);
        list = list
            .push(
                container(data)
                    .padding([0, 10])
                    .center_y(if u.height < 650. { 27 } else { 32 }),
            )
            .push(u.rule());
    }
    split(u, list, inspector(lab, u))
}
fn band(u: Ui, content: impl Into<View>) -> View {
    container(content)
        .width(Fill)
        .center_y(28)
        .padding([0, 10])
        .style(move |_| u.style(Tone::Raised))
        .into()
}
fn phases(lab: &Lab, u: Ui) -> View {
    let cw = if u.window < 1240. { 124. } else { 152. };
    let head = row![
        label(u, u.t("puff_phase")).width(cw),
        label(u, u.t("puff_metric")).width(Fill),
        label(u, u.t("studio_median"))
            .width(91)
            .align_x(iced::Right),
        label(u, u.t("puff_showing"))
            .width(128)
            .align_x(iced::Right)
    ]
    .align_y(Alignment::Center)
    .spacing(8);
    let mut list = column![band(u, head)];
    for (i, (key, icon, metric)) in STEPS.iter().copied().enumerate() {
        let done = lab.step > i;
        let active = lab.stage.active() && i == lab.step;
        let selected = i == lab.selected;
        let missing = lab.metric(metric).is_none();
        let tint = if done && !missing {
            u.p.sea
        } else if active {
            u.p.gold
        } else {
            u.p.muted
        };
        let result = if done && missing {
            "puff_missing"
        } else if done {
            "status_complete"
        } else if active {
            if lab.stage == Stage::Stopping {
                "puff_stopping"
            } else {
                "puff_sim"
            }
        } else if lab.stage == Stage::Cancelled {
            "puff_cancelled"
        } else {
            "puff_wait"
        };
        let value = lab
            .metric(metric)
            .map(|m| format!("{m} MiB"))
            .unwrap_or_else(|| "—".into());
        let mark = row![
            u.icon(
                if done && !missing { "tick" } else { icon },
                16.,
                if selected { u.p.blue } else { tint }
            ),
            u.bold(u.t(key))
                .size(13)
                .color(if selected { u.p.blue } else { u.p.text })
        ]
        .align_y(Alignment::Center)
        .width(cw)
        .spacing(8);
        let line = row![
            mark,
            u.text(metric.title(u.lang))
                .size(13)
                .color(u.p.text)
                .width(Fill),
            number(u, value, 91.).color(u.p.text),
            u.text(u.t(result))
                .size(12)
                .align_x(iced::Right)
                .color(tint)
                .width(128)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let style = if selected {
            Kind::Selected
        } else {
            Kind::Ghost
        };
        let action = u
            .action(container(line).center_y(Fill), style)
            .width(Fill)
            .padding([1, 10])
            .height(if u.height < 650. { 36 } else { 39 })
            .on_press(event(Action::Inspect(i)));
        list = list.push(action).push(u.rule());
    }
    list.into()
}

fn inspector(lab: &Lab, u: Ui) -> Column<'static, Message> {
    let compact = u.height < 690.;
    let index = lab.selected;
    let (key, icon, metric) = STEPS[index];
    let stat = summarize(lab.series(), metric);
    let median = lab.metric(metric);
    let mut body = column![
        row![
            u.icon(icon, 16., u.p.blue),
            u.bold(u.t(key)).color(u.p.blue),
            Space::new().width(Fill),
            u.mono(&lab.series().version).size(12).color(u.p.muted)
        ]
        .align_y(Alignment::Center)
        .spacing(8),
        u.heading(metric.title(u.lang)),
    ]
    .spacing(if compact { 6 } else { 11 });
    let mut readout = row![u.number(median.map(|m| format!("{m}")).unwrap_or_else(|| "—".into()))]
        .align_y(Alignment::Center)
        .spacing(8);
    if median.is_some() {
        readout = readout.push(u.mono("MiB").size(17));
    }
    if metric == Metric::Resident && median.is_some() {
        readout = readout
            .push(Space::new().width(Fill))
            .push(u.fugu(median, 79.));
    }
    let evidence = format!(
        "{}    n = {}/{}",
        u.t("studio_median"),
        stat.n,
        lab.series().runs.len()
    );
    body = body
        .push(
            container(readout)
                .width(Fill)
                .center_y(if compact { 41 } else { 56 }),
        )
        .push(u.mono(evidence).color(u.p.muted).size(12))
        .push(u.rule())
        .push(u.bold(u.t("puff_trials")));
    let max = lab
        .fixtures
        .iter()
        .filter_map(|s| summarize(s, metric).max)
        .max();
    if let Some(max) = max {
        for (i, s) in lab.fixtures.iter().enumerate() {
            let accent = if i == 0 { u.p.blue } else { u.p.sea };
            let mut rows = column![
                u.mono(format!("Cedar  {}", s.version))
                    .size(12)
                    .color(accent)
            ]
            .spacing(if compact { 5 } else { 7 });
            for r in &s.runs {
                let value = r.metrics.get(&metric).and_then(|v| *v);
                let width = value.unwrap_or_default() as f32 / max.max(1) as f32;
                let bar =
                    progress_bar(0.0..=1., width)
                        .girth(5)
                        .style(move |_| progress_bar::Style {
                            background: u.p.bar.into(),
                            bar: accent.into(),
                            border: iced::Border {
                                radius: 2.into(),
                                ..Default::default()
                            },
                        });
                let text = value
                    .map(|v| format!("{} MiB", v as f64 / 1048576.))
                    .unwrap_or_else(|| "—".into());
                rows = rows.push(
                    row![
                        u.mono(&r.run_id).size(12).width(79).color(u.p.muted),
                        bar,
                        number(u, text, 74.).size(12)
                    ]
                    .spacing(9)
                    .align_y(Alignment::Center),
                );
            }
            body = body.push(rows);
        }
        body = body.push(u.text(u.t("puff_compare_note")).color(u.p.muted).size(12));
    } else {
        body = body.push(u.text(u.t("puff_no_sample")).color(u.p.muted));
    }
    let explanation = [
        "report_def_download",
        "report_def_install",
        "report_def_ws",
        "report_def_ws",
        "report_def_program",
    ][index];
    body.push(u.rule())
        .push(
            u.text(u.t(explanation))
                .color(u.p.muted)
                .size(if compact { 12 } else { 13 }),
        )
        .push(
            u.button(u.t("puff_method"), Kind::Link)
                .on_press(Message::Go(Route::Methodology)),
        )
}

fn real(lab: &Lab, u: Ui) -> View {
    let ready = lab.doctor.as_ref().is_some_and(|d| d.lab_ready);
    let status = u.t(if lab.probing {
        "puff_checking"
    } else if ready {
        "puff_ready"
    } else if lab.doctor.is_none() {
        "status_not_run"
    } else {
        "puff_not_ready"
    });
    let mut body = column![
        row![
            u.heading(u.t("puff_inputs")).width(Fill),
            u.bold(status).color(if ready { u.p.sea } else { u.p.gold })
        ]
        .align_y(Alignment::Center),
        u.text(u.t("puff_real_hint")).color(u.p.muted),
        u.rule()
    ]
    .spacing(13);
    for (key, which, current) in [
        ("puff_recipe_pick", Pick::Recipe, &lab.recipe),
        ("puff_profile_pick", Pick::Profile, &lab.profile),
        ("puff_out_pick", Pick::Out, &lab.output),
    ] {
        let text = current
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| "—".into());
        let button = u
            .button(u.t(key), Kind::Secondary)
            .on_press_maybe((!lab.busy()).then_some(event(Action::Pick(which))));
        let value = u
            .mono(text)
            .size(12)
            .color(u.p.muted)
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph);
        body = body
            .push(
                row![button.width(185), value.width(Fill)]
                    .spacing(16)
                    .align_y(Alignment::Center),
            )
            .push(u.rule());
    }
    if lab.busy() {
        let running = lab.stage == Stage::Playing;
        body = body.push(
            u.button(
                u.t(if running {
                    "puff_cancel"
                } else {
                    "puff_stopping"
                }),
                Kind::Danger,
            )
            .on_press_maybe(running.then_some(event(Action::Cancel))),
        );
    } else {
        body = body.push(
            u.button(u.t("puff_run"), Kind::Primary)
                .on_press_maybe(lab.ready().then_some(event(Action::Start))),
        );
        if !ready && !lab.probing {
            body = body.push(u.text(u.t("puff_doctor_hint")).color(u.p.muted));
        }
    }
    if lab.stage == Stage::Stopping {
        body = body.push(u.text(u.t("puff_manual_cancel")));
    }
    if let Some(error) = &lab.problem {
        body = body.push(u.text(error.clone()).color(u.p.coral));
    }
    if let Some(dest) = &lab.destination {
        body = body.push(
            u.text(format!("{}   {}", u.t("puff_lab_result"), dest.display()))
                .size(13)
                .color(u.p.muted),
        );
    }
    let mut panel = column![u.heading(u.t("puff_host"))].spacing(13);
    let d = lab.doctor.as_ref();
    for (key, value) in [
        ("Hyper-V", d.map(|v| v.hyper_v_provider)),
        (u.t("puff_pool"), d.map(|v| v.enrollment_present)),
        (u.t("puff_service"), d.map(|v| v.guest_service_registered)),
    ] {
        let (word, tint) = match value {
            Some(true) => ("puff_yes", u.p.sea),
            Some(false) => ("puff_no", u.p.coral),
            None => ("status_not_run", u.p.muted),
        };
        panel = panel.push(pair(u, key, u.t(word), tint));
    }
    panel = panel
        .push(
            u.button(u.t("puff_verify_start"), Kind::Link)
                .on_press_maybe((!lab.busy() && !lab.probing).then_some(event(Action::Probe))),
        )
        .push(u.rule())
        .push(u.heading(u.t("puff_job")));
    if lab.stage != Stage::Ready {
        let p = lab.control.read();
        let reply = p
            .guest_reply
            .and_then(|t| t.checked_duration_since(lab.start?))
            .map(elapsed)
            .unwrap_or_else(|| "—".into());
        panel = panel
            .push(pair(
                u,
                u.t("puff_progress"),
                format!("{} / 6", p.job),
                u.p.text,
            ))
            .push(pair(u, u.t("puff_role"), p.role, u.p.text))
            .push(pair(u, u.t("puff_last_event"), p.event, u.p.text))
            .push(pair(u, u.t("puff_signals"), reply, u.p.text))
            .push(pair(u, u.t("puff_elapsed"), elapsed(lab.elapsed), u.p.text));
    } else {
        panel = panel.push(u.text(u.t("puff_paused")).color(u.p.muted));
    }
    split(u, body, panel)
}
pub(crate) fn diagnostics(lab: &Lab, u: Ui) -> View {
    let mut body = column![
        u.text(u.t("puff_verify_hint")).color(u.p.muted),
        u.button(
            u.t(if lab.probing {
                "puff_checking"
            } else {
                "puff_verify_start"
            }),
            Kind::Primary
        )
        .on_press_maybe((!lab.probing && !lab.stage.active()).then_some(event(Action::Probe)))
    ]
    .spacing(16);
    if let Some(d) = lab.doctor.as_ref() {
        let main = u.t(if d.lab_ready {
            "puff_ready"
        } else {
            "puff_not_ready"
        });
        body = body.push(u.heading(main)).push(u.mono(&d.platform));
        for (name, ok) in [
            ("Hyper-V", d.hyper_v_provider),
            (u.t("puff_pool"), d.enrollment_present),
            (u.t("puff_service"), d.guest_service_registered),
        ] {
            body = body.push(u.rule()).push(
                row![
                    u.bold(name).width(Fill),
                    u.text(u.t(if ok { "puff_yes" } else { "puff_no" }))
                        .color(if ok { u.p.sea } else { u.p.coral })
                ]
                .spacing(12),
            );
        }
        let space = d
            .available_bytes
            .map(|b| format!("{:.1} GiB", b as f64 / 1_073_741_824.))
            .unwrap_or_else(|| "—".into());
        body = body
            .push(u.rule())
            .push(row![u.bold(u.t("puff_space")).width(Fill), u.mono(space)])
            .push(row![
                u.bold(u.t("puff_leases")).width(Fill),
                u.mono(d.pending_leases.to_string())
            ]);
        if !d.lab_ready {
            body = body.push(u.text(u.t("puff_doctor_hint")));
        }
        for reason in &d.blockers {
            body = body.push(u.text(reason).size(13).color(u.p.muted));
        }
    }
    home::page(u, Route::Diagnostics, body)
}
pub(crate) fn history(lab: &Lab, u: Ui) -> View {
    let mut body = column![
        u.text(u.t("puff_history_hint")).color(u.p.muted),
        row![
            u.button(u.t("puff_journal"), Kind::Secondary)
                .on_press_maybe(
                    (!lab.stage.active()).then_some(event(Action::Pick(Pick::Journal)))
                ),
            u.button(u.t("puff_lab"), Kind::Link)
                .on_press(Message::Go(Route::Lab))
        ]
        .align_y(Alignment::Center)
        .spacing(12)
    ]
    .spacing(9);
    if lab.failed_journal {
        body = body.push(u.text(u.t("puff_journal_invalid")).color(u.p.coral));
    }
    if lab.session.is_empty() && lab.events.is_empty() {
        body = body.push(u.rule()).push(u.text(u.t("puff_history_empty")));
    }
    for (title, rows) in [("puff_session", &lab.session), ("puff_log", &lab.events)] {
        if rows.is_empty() {
            continue;
        }
        body = body.push(u.heading(u.t(title))).push(band(
            u,
            row![
                label(
                    u,
                    if title == "puff_session" {
                        u.t("puff_elapsed")
                    } else {
                        "UTC"
                    }
                )
                .width(193),
                label(u, u.t("puff_source")).width(Fill),
                label(u, u.t("puff_result")).width(Fill)
            ]
            .spacing(12),
        ));
        for entry in rows.iter().rev() {
            let status = if entry.status.starts_with("puff_") {
                u.t(&entry.status).to_owned()
            } else {
                entry.status.clone()
            };
            let tint = match entry.status.as_str() {
                "puff_done" | "puff_demo_done" | "released" | "recorded" => u.p.sea,
                "puff_failed" | "failed_released" | "release_failed" => u.p.coral,
                "puff_partial" | "puff_cancelled" => u.p.gold,
                _ => u.p.text,
            };
            let cells = row![
                u.mono(&entry.when).size(12).color(u.p.muted).width(193),
                u.text(&entry.source).width(Fill),
                u.bold(status).color(tint).width(Fill)
            ]
            .spacing(12);
            body = body.push(container(cells).padding([6, 10])).push(u.rule());
        }
    }
    home::page(u, Route::History, body)
}
