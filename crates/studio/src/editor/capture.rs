use super::widgets::{
    SEARCH, SNAPSHOT_ROW, caps, check, compact, field, meta, path, scroll, separator, strip, tag,
};
use super::{El, List, Message as M, Pick, State, labels};
use crate::ui::{Kind, Ui};
use iced::widget::{Row, column, container, row, space};
use iced::{Alignment, Fill};

impl State {
    pub(super) fn snapshots(&self, ui: Ui) -> El<'_> {
        let mut body = column![self.page_title(ui, ui.t("studio_snapshot_changes"))]
            .spacing(9)
            .padding(iced::padding::vertical(12))
            .width(Fill)
            .height(Fill);
        let open = compact(
            ui,
            ui.t("studio_open_evidence"),
            Kind::Secondary,
            (!self.busy()).then_some(M::Pick(Pick::Evidence)),
        );
        let Some(data) = self.evidence.as_ref() else {
            let mut empty = column![
                ui.bold(ui.t("studio_no_guest_evidence_loaded")).size(15),
                ui.text(ui.t("studio_capture_open_hint")),
                meta(ui, ui.t("studio_evidence_readonly")),
            ]
            .spacing(9);
            if self.is_demo() {
                empty = empty.push(meta(ui, ui.t("editor_synthetic_snapshots")));
            }
            empty = empty.push(
                row![
                    open,
                    compact(ui, ui.t("editor_go_lab"), Kind::Link, Some(M::Lab))
                ]
                .spacing(10),
            );
            return body
                .push(ui.rule())
                .push(scroll(
                    ui,
                    container(empty)
                        .max_width(700)
                        .padding(iced::padding::vertical(18)),
                ))
                .into();
        };
        let report = &data.report;
        let mut actions = row![
            open,
            compact(
                ui,
                ui.t("studio_create_draft"),
                Kind::Secondary,
                (!self.busy()).then_some(M::Draft)
            )
        ]
        .align_y(Alignment::Center)
        .spacing(8);

        actions = actions
            .push(space().width(Fill))
            .push(meta(
                ui,
                format!(
                    "{} · {} · {}",
                    report.app_id, report.version, report.method_id
                ),
            ))
            .push(tag(
                ui,
                labels::shared(ui.lang, "status", &report.status, &report.status),
                if report.status == "complete" {
                    ui.p.sea
                } else {
                    ui.p.gold
                },
            ));
        body = body
            .push(actions)
            .push(meta(ui, ui.t("studio_draft_scope")));
        let mut switches = Row::new().spacing(6).align_y(Alignment::Center);
        for (i, key) in ["studio_install_phase", "studio_launch_phase"]
            .into_iter()
            .enumerate()
        {
            switches = switches.push(compact(
                ui,
                format!("{} · {}", ui.t(key), data.layers[i].len()),
                if data.phase == i {
                    Kind::Selected
                } else {
                    Kind::Ghost
                },
                Some(M::Phase(i)),
            ));
        }
        switches = switches.push(check(
            ui,
            ui.t("studio_ambiguous_only"),
            data.ambiguous_only,
            M::Ambiguous,
        ));
        let switches = strip(ui, switches.spacing(12)).height(36);
        let search = field(ui, ui.t("studio_capture_search"), &data.query, M::Query).id(SEARCH);
        let mut controls = column![switches, search].spacing(7);
        let mut categories = Row::new().spacing(3);
        for kind in [
            None,
            Some("app"),
            Some("profile"),
            Some("registry"),
            Some("shortcut"),
            Some("startup"),
            Some("task"),
        ] {
            let title = kind.map_or(ui.t("studio_all_categories"), |k| {
                labels::category(ui.lang, k)
            });
            categories = categories.push(compact(
                ui,
                title,
                if data.category == kind {
                    Kind::Selected
                } else {
                    Kind::Ghost
                },
                Some(M::Category(kind)),
            ));
        }
        let mut operations = Row::new().spacing(3);
        for kind in [
            None,
            Some("create"),
            Some("modify"),
            Some("delete"),
            Some("rename"),
            Some("replacement"),
        ] {
            let title = kind.map_or(ui.t("studio_all_changes"), |k| {
                labels::operation(ui.lang, k)
            });
            operations = operations.push(compact(
                ui,
                title,
                if data.operation == kind {
                    Kind::Selected
                } else {
                    Kind::Ghost
                },
                Some(M::Operation(kind)),
            ));
        }
        controls = controls
            .push(strip(ui, categories).height(36))
            .push(strip(ui, operations).height(36))
            .push(ui.rule());
        if data.rows.is_empty() {
            controls = controls.push(meta(ui, ui.t("studio_capture_empty")));
        } else {
            let rows = self
                .windows
                .list(ui, List::Evidence, data.rows.len(), |pos| {
                    let index = data.rows[pos];
                    let change = &data.layers[data.phase][index];
                    let selected = data.selected == Some(index);
                    let state = if selected {
                        Kind::Selected
                    } else {
                        Kind::Ghost
                    };
                    let max = ui.width * 0.61;
                    let n = ((max - 170.) / 8.).max(10.) as usize;
                    let title = ui
                        .text(labels::shorten(&change.path, n))
                        .size(13)
                        .width(Fill);
                    let color = if change.attribution == "ambiguous" {
                        ui.p.gold
                    } else {
                        ui.p.sea
                    };
                    let mut line = row![
                        title,
                        ui.text(labels::operation(ui.lang, &change.kind))
                            .size(13)
                            .color(color)
                    ]
                    .align_y(Alignment::Center)
                    .spacing(10);

                    line = line.push(
                        ui.mono(labels::size(
                            ui.lang,
                            change.after_bytes.or(change.before_bytes),
                        ))
                        .size(12)
                        .width(83),
                    );
                    let button = ui
                        .action(container(line).width(Fill).center_y(Fill), state)
                        .width(Fill)
                        .padding([3, 8])
                        .height(SNAPSHOT_ROW - 1.)
                        .on_press(M::Observe(index));
                    column![button, ui.rule()].into()
                });
            controls = controls.push(rows);
        }
        let mut area = row![controls.width(Fill).height(Fill)]
            .spacing(18)
            .height(Fill);

        area = area.push(separator(ui)).push(
            container(self.snapshot_details(ui))
                .width(ui.width * 0.335)
                .height(Fill),
        );
        body.push(area).into()
    }

    pub(super) fn snapshot_details(&self, ui: Ui) -> El<'_> {
        let Some(data) = &self.evidence else {
            return meta(ui, ui.t("studio_no_guest_evidence_loaded")).into();
        };
        let mut details = column![ui.heading(ui.t("editor_evidence"))]
            .spacing(10)
            .width(Fill);
        if let Some(i) = data.selected {
            let change = &data.layers[data.phase][i];
            details = details
                .push(ui.bold(labels::filename(&change.path)).size(14))
                .push(path(ui, &change.path))
                .push(meta(
                    ui,
                    format!(
                        "{}  ·  {}",
                        change.evidence_id,
                        labels::category(ui.lang, &change.category)
                    ),
                ))
                .push(meta(
                    ui,
                    format!(
                        "{}  ·  {}",
                        labels::operation(ui.lang, &change.kind),
                        labels::attribution(ui.lang, &change.attribution)
                    ),
                ))
                .push(ui.text(&change.reason).size(13))
                .push(caps(ui, ui.t("studio_before_after")))
                .push(path(
                    ui,
                    format!(
                        "{} → {}",
                        labels::bytes(change.before_bytes),
                        labels::bytes(change.after_bytes)
                    ),
                ));
            if let Some(previous) = &change.before_path {
                details = details
                    .push(caps(ui, ui.t("studio_previous_path")))
                    .push(path(ui, previous));
            }
            if let Some(hash) = &change.sha256 {
                details = details.push(caps(ui, "SHA-256")).push(path(ui, hash));
            }
        }
        let r = &data.report;
        details = details
            .push(ui.rule())
            .push(caps(ui, ui.t("studio_coverage_and_gaps")))
            .push(meta(
                ui,
                format!("{} · {} · {}", r.run_id, r.started_utc, r.os_build),
            ))
            .push(meta(
                ui,
                format!("{} · {} · {}", r.arch, r.channel, r.collector_version),
            ))
            .push(meta(ui, r.coverage.join(" · ")));
        if !r.issues.is_empty() {
            details = details.push(ui.text(r.issues.join(", ")).size(13).color(ui.p.coral));
        }
        details = details.push(path(ui, format!("SHA-256  {}", r.evidence_sha256)));
        scroll(ui, details).height(Fill).into()
    }
}
