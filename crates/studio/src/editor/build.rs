use super::widgets::{
    BLOCKER_ROW, ROW, caps, compact, icon_button, meta, path, scroll, separator, tag,
};
use super::{El, List, Message as M, Page, Pick, State, labels};
use crate::ui::{Kind, Ui};
use iced::widget::{column, container, row, space};
use iced::{Alignment, Fill};

impl State {
    pub(super) fn build(&self, ui: Ui) -> El<'_> {
        let project = &self.project;
        let allowed = project.build_allowed();
        let generate = allowed && !self.busy();
        let plan = &project.plan;
        let heading = self.page_title(ui, ui.t("studio_build_package"));
        let mut summary = row![
            tag(
                ui,
                ui.t(if allowed {
                    "studio_eligible"
                } else {
                    "studio_blocked"
                }),
                if allowed { ui.p.sea } else { ui.p.gold }
            ),
            compact(
                ui,
                ui.t("studio_recheck_plan"),
                Kind::Secondary,
                Some(M::Check)
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        summary = summary.push(space().width(Fill)).push(meta(
            ui,
            format!(
                "{} · {} · {}",
                plan.arch,
                labels::scope(ui.lang, &plan.scope),
                plan.app_id
            ),
        ));
        let mut body = column![summary, caps(ui, ui.t("studio_plan_checks"))]
            .spacing(12)
            .width(Fill);
        let blockers = &project.lint.blockers;
        if blockers.is_empty() {
            body = body.push(ui.text(ui.t("studio_plan_checks_passed")).color(ui.p.sea));
        } else {
            let rows = self.windows.list(ui, List::Blockers, blockers.len(), |i| {
                let b = &blockers[i];
                let key = b
                    .evidence_id
                    .as_deref()
                    .unwrap_or_else(|| ui.t("studio_plan"));
                let row = row![
                    ui.mono(labels::shorten(key, 14))
                        .size(12)
                        .color(ui.p.gold)
                        .width(106),
                    ui.text(labels::shared(ui.lang, "blocker", &b.code, &b.message))
                        .size(13)
                        .width(Fill)
                ]
                .spacing(12)
                .align_y(Alignment::Center);
                let action =
                    b.evidence_id.clone().map(M::Reveal).or_else(|| {
                        super::product::is_product(b).then_some(M::Page(Page::Product))
                    });
                let button = ui
                    .action(container(row).width(Fill).center_y(Fill), Kind::Ghost)
                    .padding([3, 5])
                    .height(BLOCKER_ROW - 1.)
                    .width(Fill)
                    .on_press_maybe(action);
                column![button, ui.rule()].into()
            });
            body = body.push(container(rows).height((blockers.len().min(4) as f32) * BLOCKER_ROW));
        }
        if project.synthetic() || project.captured() {
            body = body
                .push(meta(
                    ui,
                    ui.t(if project.synthetic() {
                        "studio_demo_build_disabled"
                    } else {
                        "studio_draft_build_disabled"
                    }),
                ))
                .push(compact(
                    ui,
                    ui.t("editor_from_folder"),
                    Kind::Secondary,
                    Some(M::Portable),
                ));
        } else {
            body = body
                .push(caps(ui, ui.t("editor_product")))
                .push(self.product_card(ui))
                .push(
                    row![
                        caps(ui, ui.t("studio_local_object_store")),
                        compact(
                            ui,
                            ui.t("studio_choose"),
                            Kind::Ghost,
                            (!self.busy()).then_some(M::Pick(Pick::Store))
                        )
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .push(path(ui, self.store.to_string_lossy()))
                .push(meta(ui, ui.t("studio_output_hint")));
        }
        let source = icon_button(
            ui,
            "dl",
            ui.t("studio_export_wix_source"),
            Kind::Secondary,
            generate.then_some(M::Pick(Pick::Source)),
        );
        let build = icon_button(
            ui,
            "box",
            ui.t("studio_build_msi"),
            Kind::Primary,
            generate.then_some(M::Pick(Pick::Msi)),
        );
        body = body.push(row![source, build].align_y(Alignment::Center).spacing(10));
        body = body.push(meta(ui, ui.t("studio_builder_hint")));
        if let Some(output) = &self.output {
            body = body
                .push(caps(ui, ui.t("studio_last_local_output")))
                .push(path(ui, output));
        }
        let manifest_width = (ui.width * 0.49).floor();
        let rows = self
            .windows
            .list(ui, List::Manifest, plan.entries.len(), |i| {
                let entry = &plan.entries[i];
                let color = match entry.decision {
                    bloatmark_packaging::Decision::Review => ui.p.gold,
                    bloatmark_packaging::Decision::Include => ui.p.sea,
                    bloatmark_packaging::Decision::Exclude => ui.p.muted,
                };
                let max_chars = ((manifest_width - 232.) / 7.).max(14.) as usize;
                let fields = row![
                    ui.mono(labels::shorten(&entry.evidence_id, 9))
                        .size(12)
                        .color(ui.p.muted)
                        .width(76),
                    ui.text(labels::shorten(&entry.target, max_chars))
                        .size(13)
                        .width(Fill)
                        .wrapping(iced::widget::text::Wrapping::None),
                    ui.text(labels::state(ui.lang, entry.decision))
                        .size(12)
                        .color(color)
                        .width(110),
                ]
                .spacing(8)
                .align_y(Alignment::Center);
                let line = ui
                    .action(container(fields).center_y(Fill).width(Fill), Kind::Ghost)
                    .height(ROW - 1.)
                    .width(Fill)
                    .padding([0, 5])
                    .clip(true)
                    .on_press(M::Reveal(entry.evidence_id.clone()));
                column![line, ui.rule()].into()
            });
        let preview = column![
            row![
                ui.heading(ui.t("studio_plan_preview")),
                space().width(Fill),
                ui.mono(plan.entries.len().to_string())
                    .color(ui.p.muted)
                    .size(12)
            ]
            .align_y(Alignment::Center),
            path(
                ui,
                format!("{}  {}", ui.t("studio_source_digest"), plan.source_sha256)
            ),
            ui.rule(),
            rows
        ]
        .spacing(9)
        .width(manifest_width)
        .height(Fill);
        let work = row![
            scroll(ui, body).width(Fill).height(Fill),
            separator(ui),
            preview
        ]
        .spacing(14)
        .height(Fill);
        column![heading, work]
            .spacing(12)
            .padding(iced::padding::vertical(12))
            .height(Fill)
            .into()
    }

    pub(super) fn checks(&self, ui: Ui) -> El<'_> {
        let title = self.page_title(ui, ui.t("studio_msi_verification"));
        let open = compact(
            ui,
            ui.t("studio_open_build_folder"),
            Kind::Secondary,
            (!self.busy()).then_some(M::Pick(Pick::Report)),
        );
        let save = compact(
            ui,
            ui.t("studio_export_report"),
            Kind::Secondary,
            (self.verification.is_some() && !self.busy()).then_some(M::Pick(Pick::SaveReport)),
        );
        let actions = row![open, save].spacing(9);
        let mut body = column![
            actions,
            meta(ui, ui.t("studio_verification_scope")),
            ui.rule()
        ]
        .spacing(14)
        .width(Fill);
        if let Some(report) = &self.verification {
            let color = |status: &str| match status {
                "passed" => ui.p.sea,
                "failed" => ui.p.coral,
                _ => ui.p.gold,
            };
            let status = |value: &str| labels::shared(ui.lang, "status", value, value).to_string();
            body = body
                .push(
                    row![
                        caps(ui, ui.t("studio_overall")),
                        tag(ui, status(&report.status), color(&report.status))
                    ]
                    .spacing(10),
                )
                .push(path(ui, format!("SHA-256  {}", report.sha256)));
            for check in &report.checks {
                let title = labels::shared(ui.lang, "check", &check.id, &check.id);
                let mut row = row![
                    tag(ui, status(&check.status), color(&check.status)),
                    ui.bold(title).size(13).width(Fill)
                ]
                .spacing(12)
                .align_y(Alignment::Center);
                if let Some(code) = check.exit_code {
                    row = row.push(meta(ui, format!("{}  {code}", ui.t("studio_exit"))));
                }
                let description = if check.status == "pending" {
                    ui.t("check_waiting")
                } else {
                    &check.message
                };
                body = body.push(ui.rule()).push(row).push(meta(ui, description));
            }
        } else {
            body = body
                .push(ui.bold(ui.t("studio_no_build_selected")))
                .push(meta(ui, ui.t("studio_verification_hint")))
                .push(compact(
                    ui,
                    ui.t("studio_build_package"),
                    Kind::Link,
                    Some(M::Page(Page::Build)),
                ));
        }
        column![title, scroll(ui, body).height(Fill)]
            .spacing(17)
            .padding(iced::padding::vertical(12))
            .height(Fill)
            .into()
    }
}
