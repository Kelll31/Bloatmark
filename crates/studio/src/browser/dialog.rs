use super::{
    Dialog, Message as M, State, View,
    controls::{input, scroll, styled},
    format,
    model::Record,
};
use crate::{
    Route,
    ui::{Kind, Tone, Ui},
};
use bloatmark_core::{Metric, Status};
use iced::{
    Background, Center, Color, Fill, Length, Right,
    widget::{column, container, opaque, row, space, stack},
};

pub(super) const SCROLL: &str = "browser-dialog";
fn raw(ui: Ui, record: &Record, k: Metric, side: &str) -> View<'static> {
    let stat = &record.stats[&k];
    let coverage = format!(
        "n = {}",
        format::count(stat.n, record.series.trials.len(), ui.lang)
    );
    let name = format!("{side}{}", record.caption());
    let mut list = column![
        ui.rule(),
        row![ui.bold(name).width(Fill), ui.mono(coverage)]
            .align_y(Center)
            .spacing(8)
    ]
    .spacing(8)
    .width(Fill);
    if stat.n > 0 {
        let median = format::display(k, stat.median, ui.lang, false);
        let text = format!(
            "{} {median}   ·   {} {}",
            ui.t("studio_median"),
            ui.t("browser_minmax"),
            format::range(record, k, ui.lang)
        );
        list = list.push(ui.text(text).size(14));
    }
    if !stat.eligible {
        list = list.push(
            ui.text(
                ui.lang
                    .render("browser_trial_short", &[("n", &stat.n.to_string())]),
            )
            .size(14)
            .color(ui.p.coral),
        );
    }
    for (i, t) in record.series.trials.iter().enumerate() {
        let value = t.metrics.get(&k).copied().flatten();
        let status = ui.t(match t.status {
            Status::Failed => "status_failed",
            Status::Partial => "status_partial",
            Status::Complete if t.quality_issue => "browser_flagged",
            Status::Complete if value.is_none() => "browser_no_data",
            Status::Complete => "status_complete",
        });
        let eligible = t.status == Status::Complete && !t.quality_issue && value.is_some();
        let number = ui
            .mono(value.map_or_else(|| "—".into(), |n| n.to_string()))
            .size(13)
            .align_x(Right);
        let status = ui
            .text(status)
            .size(13)
            .color(if eligible { ui.p.muted } else { ui.p.coral })
            .width(Fill);
        list = list.push(
            row![ui.mono(format!("#{:02}", i + 1)).size(13), status, number]
                .align_y(Center)
                .spacing(8),
        );
    }
    list.into()
}

impl State {
    fn detail(&self, ui: Ui, k: Metric) -> View<'static> {
        let metadata = format!(
            "{}   ·   {}",
            format::source(k, ui.lang, self.is_pilot()),
            format::unit(k, ui.lang)
        );
        let data = self.data();
        let mut detail = column![
            ui.bold(k.title(ui.lang)).size(16),
            ui.mono(k.key()).size(12).color(ui.p.sea),
            ui.text(format::definition(k, ui.lang, self.is_pilot()))
                .size(14),
            ui.text(ui.t("studio_index_median_hint"))
                .size(14)
                .color(ui.p.muted),
            ui.text(metadata).size(13),
            ui.text(self.provenance(ui)).size(13).color(ui.p.muted),
        ]
        .spacing(10)
        .width(Fill);
        if self.route != Route::Report && data.comparison.is_some() {
            for (i, &id) in data.chosen.iter().enumerate() {
                detail = detail.push(raw(
                    ui,
                    &data.rows[id],
                    k,
                    if i == 0 { "A   ·   " } else { "B   ·   " },
                ));
            }
        } else if let Some(record) = data.active() {
            detail = detail.push(raw(ui, record, k, ""));
        }
        detail
            .push(
                ui.text(ui.t(if self.is_pilot() {
                    "browser_pilot_summary"
                } else {
                    "report_aggregation"
                }))
                .size(13)
                .color(ui.p.muted),
            )
            .into()
    }

    fn dialog_content(&self, ui: Ui, dialog: Dialog) -> (&'static str, View<'static>, usize) {
        let data = self.data();
        let button = |label: String, kind: Kind, index: usize, action: M| {
            ui.action(
                container(ui.bold(label).size(14))
                    .center_x(Fill)
                    .center_y(Fill),
                kind,
            )
            .width(Fill)
            .style(styled(ui, kind, self.dialog_focus == index))
            .on_press(action)
        };
        match dialog {
            Dialog::Info(k) => (ui.t("browser_definition"), self.detail(ui, k), 0),
            Dialog::Confirm(a, b) => {
                let text = column![
                    ui.text(ui.t("browser_suggestion")).color(ui.p.muted),
                    ui.bold(format!("A    {}", data.rows[a].caption())),
                    ui.bold(format!("B    {}", data.rows[b].caption())),
                    button(
                        ui.t("browser_compare_go").to_owned(),
                        Kind::Primary,
                        0,
                        M::Confirm
                    )
                ]
                .spacing(14);
                (ui.t("browser_confirm"), text.into(), 1)
            }
            Dialog::NoPair(id) => {
                let text = column![
                    ui.bold(data.rows[id].caption()),
                    ui.text(ui.t("browser_no_pair")).color(ui.p.muted),
                    button(
                        ui.t("browser_back").to_owned(),
                        Kind::Primary,
                        0,
                        M::Confirm
                    )
                ]
                .spacing(14);
                (ui.t("browser_select_pair"), text.into(), 1)
            }
            Dialog::Replace(id) => {
                let mut content = column![ui.bold(data.rows[id].caption())].spacing(12);
                for (i, &old) in data.chosen.iter().enumerate() {
                    let prefix = ui.lang.render(
                        "browser_replace_side",
                        &[("side", if i == 0 { "A" } else { "B" })],
                    );
                    let label = format!("{prefix}   ·   {}", data.rows[old].caption());
                    content = content.push(button(label, Kind::Secondary, i, M::Replace(i)));
                }
                (ui.t("browser_replace"), content.into(), data.chosen.len())
            }
            Dialog::Choose(side) => {
                let candidates = self.candidates(side);
                let submit = candidates
                    .get(self.dialog_focus)
                    .copied()
                    .map_or(M::Close, M::Choose);
                let mut content =
                    column![input(ui, &self.selector_query, true, true, Some(submit))].spacing(8);
                if candidates.is_empty() {
                    content = content.push(ui.text(ui.t("browser_match")).color(ui.p.muted));
                }
                for (i, &id) in candidates.iter().enumerate() {
                    let r = &data.rows[id];
                    let label = format!("{}   ·   {}", r.caption(), &r.id[..8]);
                    let active = data.chosen.get(side) == Some(&id);
                    let kind = if active { Kind::Selected } else { Kind::Ghost };
                    content = content.push(button(label, kind, i, M::Choose(id)).height(32));
                }
                (
                    ui.t("studio_select_version"),
                    content.into(),
                    candidates.len(),
                )
            }
        }
    }

    pub(super) fn overlay<'a>(&'a self, ui: Ui, dialog: Dialog, base: View<'a>) -> View<'a> {
        let (title, body, last) = self.dialog_content(ui, dialog);
        let pad = 20;
        let close = ui
            .button(ui.t("browser_close"), Kind::Secondary)
            .style(styled(ui, Kind::Secondary, self.dialog_focus == last))
            .on_press(M::Close);
        let max_height = (ui.height - 2. * pad as f32 - 145.).max(60.);
        let body = container(scroll(ui, body).id(SCROLL).height(Length::Shrink))
            .max_height(max_height)
            .width(Fill);
        let heading = ui.heading(title).size(18);
        let content = column![heading, body, row![space().width(Fill), close]]
            .width(Fill)
            .spacing(18);
        let panel = container(content)
            .id(crate::ui::DIALOG)
            .padding(pad)
            .max_width(490)
            .width(Fill)
            .style(move |_| {
                let mut style = ui.style(Tone::Panel);
                style.border.radius = 7.into();
                style
            });
        let layer = container(panel)
            .align_x(Center)
            .center_x(Fill)
            .center_y(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(Color {
                    a: if ui.dark { 0.65 } else { 0.35 },
                    ..ui.p.ink
                })),
                ..Default::default()
            });
        stack![base, opaque(layer)].width(Fill).height(Fill).into()
    }
}
