use super::widgets::{HISTORY_ROW, caps, compact, field, meta, path, scroll, separator};
use super::{El, List, Message as M, Page, Pick, State, labels};
use crate::ui::{Kind, Ui};
use bloatmark_packaging::{Decision, can_include};
use iced::widget::{column, container, row, space};
use iced::{Alignment, Border, Color, Fill};

impl State {
    pub(super) fn inspector(&self, ui: Ui) -> El<'_> {
        let Some(i) = self.project.index.selection else {
            return column![
                ui.heading(ui.t("studio_inspector")),
                meta(
                    ui,
                    ui.t(if self.reviewed_filter() {
                        "editor_review_complete"
                    } else {
                        "studio_select_entry_hint"
                    })
                ),
                compact(
                    ui,
                    ui.t("studio_history"),
                    Kind::Link,
                    Some(M::Page(Page::History))
                )
            ]
            .spacing(12)
            .into();
        };
        let project = &self.project;
        let entry = &project.plan.entries[i];
        let allowed = can_include(entry, &project.plan.kind);
        let name = labels::filename(&entry.target);
        let mut details = column![
            ui.heading(ui.t("studio_inspector")),
            column![
                ui.bold(name).size(15),
                meta(
                    ui,
                    format!(
                        "{} · {} · {}",
                        entry.evidence_id,
                        labels::kind(ui.lang, &entry.kind),
                        labels::size(ui.lang, project.index.sizes[i])
                    )
                ),
            ]
            .spacing(3),
            column![caps(ui, ui.t("editor_target")), path(ui, &entry.target)].spacing(5),
            ui.rule()
        ]
        .spacing(12)
        .width(Fill);
        let mut decisions = column![ui.bold(ui.t("editor_decision")).size(13)]
            .spacing(3)
            .width(Fill);
        for d in [Decision::Include, Decision::Exclude, Decision::Review] {
            let selected = d == entry.decision;
            let enabled = d != Decision::Include || allowed;
            let color = if !enabled {
                ui.p.muted
            } else if selected {
                ui.p.blue
            } else {
                ui.p.text
            };
            let inner = container(space())
                .width(7)
                .height(7)
                .style(move |_| container::Style {
                    background: Some(
                        if selected {
                            ui.p.blue
                        } else {
                            Color::TRANSPARENT
                        }
                        .into(),
                    ),
                    border: Border {
                        radius: 8.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
            let indicator = container(inner)
                .center(15)
                .style(move |_| container::Style {
                    border: Border {
                        width: 1.5,
                        color: if selected { ui.p.blue } else { ui.p.control },
                        radius: 12.into(),
                    },
                    ..Default::default()
                });
            let shortcut = match d {
                Decision::Include => "Alt+I",
                Decision::Exclude => "Alt+E",
                Decision::Review => "Alt+R",
            };
            let contents = row![
                indicator,
                ui.text(labels::decision(ui.lang, d)).size(13).color(color),
                space().width(Fill),
                ui.mono(if enabled { shortcut } else { "" })
                    .size(11)
                    .color(ui.p.muted),
            ]
            .spacing(9)
            .align_y(Alignment::Center);
            decisions = decisions.push(
                ui.action(container(contents).width(Fill).center_y(Fill), Kind::Ghost)
                    .padding([3, 3])
                    .width(Fill)
                    .height(26)
                    .on_press_maybe(enabled.then_some(M::Decide(d))),
            );
        }
        if !allowed {
            decisions = decisions.push(meta(
                ui,
                ui.t(if entry.kind == "user_data" {
                    "studio_personal_data_excluded"
                } else {
                    "studio_inclusion_restricted"
                }),
            ));
        }
        for &b in &project.index.blockers[i] {
            let blocker = &project.lint.blockers[b];
            decisions = decisions.push(
                ui.text(labels::shared(
                    ui.lang,
                    "blocker",
                    &blocker.code,
                    &blocker.message,
                ))
                .size(12)
                .color(ui.p.gold),
            );
        }
        let fields = column![
            field(ui, ui.t("studio_note_hint"), &self.note, M::Note).id("review-note"),
            row![
                meta(ui, ui.t("studio_operator")),
                field(ui, ui.t("studio_operator"), &self.actor, M::Actor).padding([6, 8])
            ]
            .spacing(9)
            .align_y(Alignment::Center),
        ]
        .spacing(8);
        details = details.push(decisions).push(fields);
        details = details.push(ui.rule());
        let source = labels::source_key(&project.plan.kind, entry);
        let mut proof = column![
            ui.bold(ui.t("editor_evidence")).size(13),
            meta(ui, format!("{} · {}", ui.t("studio_source"), ui.t(source))),
            meta(
                ui,
                format!(
                    "{} · {}",
                    ui.t("studio_initial_rule"),
                    labels::reason(ui.lang, &entry.reason)
                )
            ),
        ]
        .spacing(5);
        if project.captured() {
            if let Some(data) = &self.evidence {
                if let Some((phase, index)) = data.linked(project, i) {
                    let change = &data.layers[phase][index];
                    proof = proof
                        .push(meta(
                            ui,
                            format!(
                                "{} · {}",
                                labels::operation(ui.lang, &change.kind),
                                labels::attribution(ui.lang, &change.attribution)
                            ),
                        ))
                        .push(meta(
                            ui,
                            format!(
                                "{} · {} → {}",
                                ui.t("studio_bytes"),
                                labels::bytes(change.before_bytes),
                                labels::bytes(change.after_bytes)
                            ),
                        ))
                        .push(compact(
                            ui,
                            ui.t("studio_inspect_change"),
                            Kind::Link,
                            Some(M::Reinspect),
                        ));
                } else {
                    proof = proof.push(meta(ui, ui.t("studio_inspect_change_mismatch")));
                }
            } else {
                proof = proof
                    .push(meta(ui, ui.t("studio_inspect_change_hint")))
                    .push(compact(
                        ui,
                        ui.t("studio_snapshots"),
                        Kind::Link,
                        Some(M::Page(Page::Capture)),
                    ));
            }
        } else if project.synthetic() {
            proof = proof.push(meta(ui, ui.t("editor_no_snapshot")));
        }
        if let Some(digest) = entry.source_ref.as_ref() {
            proof = proof
                .push(
                    row![
                        caps(ui, "SHA-256"),
                        compact(
                            ui,
                            ui.t("studio_copy"),
                            Kind::Link,
                            Some(M::Copy(digest.clone()))
                        )
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .push(path(ui, digest));
        }
        details = details.push(proof).push(ui.rule());
        let mut history = column![caps(ui, ui.t("studio_decision_log"))].spacing(8);
        if project.index.history[i].is_empty() {
            history = history.push(meta(ui, ui.t("studio_no_manual_decisions_yet")));
        }
        for &h in project.index.history[i].iter().rev().take(3) {
            let record = &project.plan.history[h];
            history = history
                .push(
                    ui.text(format!(
                        "{} → {} · {}",
                        labels::state(ui.lang, record.before),
                        labels::state(ui.lang, record.after),
                        record.actor
                    ))
                    .size(13),
                )
                .push(meta(ui, &record.utc));
            if !record.note.is_empty() {
                history = history.push(meta(ui, &record.note));
            }
        }
        details = details.push(history).push(compact(
            ui,
            ui.t("studio_history"),
            Kind::Link,
            Some(M::Page(Page::History)),
        ));
        scroll(ui, details.padding(iced::padding::right(6)))
            .id("editor-inspector")
            .height(Fill)
            .into()
    }

    pub(super) fn history(&self, ui: Ui) -> El<'_> {
        let records = &self.project.plan.history;
        let head = self.page_title(ui, ui.t("studio_decision_history"));
        let actions = row![
            compact(
                ui,
                ui.t("studio_reuse_plan"),
                Kind::Secondary,
                Some(M::Pick(Pick::Reuse))
            ),
            compact(
                ui,
                ui.t("studio_undo"),
                Kind::Secondary,
                self.project.can_undo().then_some(M::Undo)
            ),
            meta(ui, ui.t("editor_record_hint"))
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let mut page = column![head, actions, ui.rule()]
            .padding(iced::padding::vertical(12))
            .spacing(12)
            .height(Fill)
            .width(Fill);
        let Some(last) = records.len().checked_sub(1) else {
            return page.push(ui.text(ui.t("studio_history_empty"))).into();
        };
        let selected = self.record.filter(|v| *v <= last).unwrap_or(last);
        let side = (ui.width * 0.30).clamp(330., 400.);
        let width = ui.width - side - 30.;
        let show_time = width >= 800.;
        let title = |name: &str| caps(ui, name);
        let mut headers = row![
            title("ID").width(79),
            title(ui.t("editor_item")).width(Fill)
        ]
        .spacing(9)
        .align_y(Alignment::Center);
        if show_time {
            headers = headers.push(title("UTC").width(172));
        }
        headers = headers
            .push(title(ui.t("studio_operator")).width(110))
            .push(title(ui.t("editor_decision")).width(180));
        let header = container(headers)
            .padding([6, 7])
            .width(Fill)
            .style(move |_| container::Style::default().background(ui.p.raised));
        let rows = self.windows.list(ui, List::History, records.len(), |i| {
            let index = last - i;
            let r = &records[index];
            let line_width = width - 415. - if show_time { 180. } else { 0. };
            let mut cells = row![
                ui.mono(labels::shorten(&r.evidence_id, 9))
                    .size(12)
                    .width(79)
                    .color(ui.p.muted),
                ui.text(labels::shorten(
                    &r.target,
                    (line_width / 7.).max(12.) as usize
                ))
                .size(13)
                .width(Fill)
                .wrapping(iced::widget::text::Wrapping::None),
            ]
            .align_y(Alignment::Center)
            .spacing(9);
            if show_time {
                let stamp = if self.preview {
                    "DEMO".into()
                } else {
                    r.utc.chars().take(19).collect::<String>().replace('T', " ")
                };
                cells = cells.push(ui.mono(stamp).size(12).color(ui.p.muted).width(172));
            }
            cells = cells
                .push(ui.text(labels::shorten(&r.actor, 12)).size(12).width(110))
                .push(
                    ui.text(format!(
                        "{} → {}",
                        labels::state(ui.lang, r.before),
                        labels::state(ui.lang, r.after)
                    ))
                    .size(12)
                    .width(180),
                );
            let btn = ui
                .action(
                    container(cells).center_y(Fill).width(Fill),
                    if index == selected {
                        Kind::Selected
                    } else {
                        Kind::Ghost
                    },
                )
                .height(HISTORY_ROW - 1.)
                .width(Fill)
                .padding([0, 7])
                .clip(true)
                .on_press(M::Record(index));
            column![btn, ui.rule()].into()
        });
        let table = column![header, ui.rule(), rows].width(Fill).height(Fill);
        let event = &records[selected];
        let stamp = if self.preview {
            "DEMO"
        } else {
            event.utc.as_str()
        };
        let mut detail = column![
            ui.heading(format!("{}   #{}", ui.t("studio_record"), selected + 1)),
            path(ui, format!("{}  ·  {}", event.evidence_id, stamp)),
            ui.rule(),
            caps(ui, ui.t("editor_target")),
            path(ui, &event.target),
            caps(ui, ui.t("editor_decision")),
            ui.text(format!(
                "{} → {}",
                labels::state(ui.lang, event.before),
                labels::state(ui.lang, event.after)
            )),
            caps(ui, ui.t("studio_operator")),
            ui.text(&event.actor)
                .wrapping(iced::widget::text::Wrapping::Glyph),
            caps(ui, ui.t("editor_note")),
            ui.text(if event.note.is_empty() {
                "—"
            } else {
                event.note.as_str()
            })
            .wrapping(iced::widget::text::Wrapping::Glyph),
        ]
        .spacing(8)
        .width(Fill);
        if let Some(hash) = &event.source_ref {
            detail = detail.push(caps(ui, "SHA-256")).push(path(ui, hash));
        }
        let inspect = compact(
            ui,
            ui.t("editor_open_target"),
            Kind::Secondary,
            Some(M::Reveal(event.evidence_id.clone())),
        );
        detail = detail.push(ui.rule()).push(inspect);
        let work = row![
            table,
            separator(ui),
            scroll(ui, detail).width(side).height(Fill)
        ]
        .spacing(14)
        .height(Fill);
        page = page.push(work);
        page.into()
    }
}
