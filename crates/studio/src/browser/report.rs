use super::{
    Focus, Message as M, SCROLL, State, View, chart,
    controls::{app_mark, badge, band, compact, icon_action, row_style, scroll, styled, tag},
    format,
    model::{Record, Stage},
};
use crate::{
    Route,
    ui::{Kind, Ui},
};
use bloatmark_core::Metric;
use iced::{
    Background, Bottom, Center, Fill, Length, Right,
    widget::{column, container, row, scrollable, space},
};

pub(super) const DETAIL: &str = "browser-detail";

fn steps(ui: Ui, stages: &[Stage], current: Stage, focus: Focus) -> View<'static> {
    let mut bar = row![].align_y(Center).width(Fill);
    for &stage in stages {
        let active = stage == current;
        let color = if active { ui.p.text } else { ui.p.muted };
        let group = row![
            ui.icon(stage.icon(), 15., color),
            ui.bold(stage.label(ui.lang)).size(12).color(color)
        ]
        .spacing(7)
        .align_y(Center);
        let line = container(space())
            .width(Fill)
            .height(2)
            .style(move |_| container::Style {
                background: active.then_some(Background::Color(ui.p.gold)),
                ..Default::default()
            });
        let content = column![container(group).center_x(Fill).center_y(Fill), line];
        bar = bar.push(
            ui.action(content, Kind::Ghost)
                .padding(0)
                .height(34)
                .width(Fill)
                .style(row_style(ui, false, focus == Focus::Stage(stage)))
                .on_press(M::SetMetric(stage.metrics()[0])),
        );
    }
    column![ui.rule(), bar, ui.rule()].width(Fill).into()
}

fn label(ui: Ui, k: Metric) -> &'static str {
    if k == Metric::ClosedResident {
        ui.t("browser_short_closed")
    } else {
        k.title(ui.lang)
    }
}

fn table_row(
    ui: Ui,
    r: &Record,
    k: Option<Metric>,
    group: bool,
    focus: Focus,
    selected: Metric,
) -> View<'static> {
    let tight = compact(ui);
    let mut cells = row![]
        .align_y(Center)
        .spacing(if tight { 7 } else { 12 })
        .width(Fill);
    let phase = if tight { 77 } else { 96 };
    let number = if tight { 94 } else { 116 };
    let status = if tight { 91 } else { 124 };
    let header = |key: &str| ui.bold(ui.t(key)).size(12).color(ui.p.muted);
    let body: View<'_> = if let Some(metric) = k {
        let stage = Stage::of(metric);
        let stats = &r.stats[&metric];
        let value = format::display(metric, stats.median, ui.lang, false);
        let active = metric == selected;
        let (state, color) = if stats.eligible {
            ("browser_sample_ready", ui.p.sea)
        } else if stats.n == 0 {
            ("browser_none", ui.p.muted)
        } else {
            ("browser_sample_short", ui.p.coral)
        };
        let title = label(ui, metric);
        let phase_label = if group { stage.label(ui.lang) } else { "" };
        cells = cells
            .push(ui.text(phase_label).size(12).color(ui.p.muted).width(phase))
            .push(
                ui.text(title)
                    .color(if active { ui.p.blue } else { ui.p.text })
                    .size(if tight { 12 } else { 13 })
                    .width(Fill),
            )
            .push(
                ui.mono(value)
                    .size(12)
                    .color(if stats.n == 0 { ui.p.muted } else { ui.p.text })
                    .width(number)
                    .align_x(Right),
            )
            .push(
                ui.mono(stats.n.to_string())
                    .size(12)
                    .width(28)
                    .align_x(Right),
            )
            .push(
                ui.text(ui.t(state))
                    .size(12)
                    .color(color)
                    .width(status)
                    .align_x(Right),
            );
        let stripe = container(space())
            .width(2)
            .height(Fill)
            .style(move |_| container::Style {
                background: active.then_some(Background::Color(ui.p.blue)),
                ..Default::default()
            });
        let content = row![
            stripe,
            container(cells).center_y(Fill).padding([0, 8]).width(Fill)
        ];
        ui.action(content, Kind::Ghost)
            .width(Fill)
            .height(if tight { 28 } else { 36 })
            .padding(0)
            .style(row_style(ui, active, focus == Focus::Related(metric)))
            .on_press(if active {
                M::Detail(metric)
            } else {
                M::SetMetric(metric)
            })
            .into()
    } else {
        cells = cells
            .push(header("browser_phase").width(phase))
            .push(header("report_metric").width(Fill))
            .push(header("studio_median").width(number).align_x(Right))
            .push(
                ui.bold("n")
                    .size(12)
                    .color(ui.p.muted)
                    .width(28)
                    .align_x(Right),
            )
            .push(header("browser_status").width(status).align_x(Right));
        container(cells)
            .width(Fill)
            .center_y(28)
            .padding([0, 9])
            .style(move |_| band(ui))
            .into()
    };
    column![body, ui.rule()].width(Fill).into()
}

fn reading(ui: Ui, r: &Record, k: Metric) -> View<'static> {
    let Some(value) = r.median(k) else {
        return ui
            .heading(ui.t("browser_no_data"))
            .size(23)
            .color(ui.p.muted)
            .into();
    };
    let (number, unit) = format::parts(k, value, ui.lang, false);
    let size = if number.len() > 10 { 24 } else { 32 };
    row![ui.number(number).size(size), ui.bold(unit).size(16)]
        .spacing(6)
        .align_y(Bottom)
        .into()
}

impl State {
    fn report_header(&self, ui: Ui, r: &Record) -> View<'static> {
        let back = ui
            .button(ui.t("report_index"), Kind::Link)
            .style(styled(ui, Kind::Link, self.focus == Focus::Back))
            .padding([3, 1])
            .on_press(M::Route(Route::Index));
        let identity = row![
            back,
            ui.icon("arrow", 14., ui.p.muted),
            app_mark(ui, 34., r.is_pilot()),
            ui.title(r.name()),
            badge(ui, r.version())
        ]
        .align_y(Center)
        .spacing(10);
        let meta = format!(
            "{}   /   {}   /   {}",
            r.series.arch,
            r.series.method_id,
            format::date(r, ui.lang)
        );
        let compare = icon_action(
            ui,
            "swap",
            ui.t("browser_compare_go"),
            Kind::Secondary,
            self.focus == Focus::Compare,
        )
        .on_press(M::CompareCurrent);
        let export = icon_action(
            ui,
            "dl",
            ui.t("browser_export"),
            Kind::Primary,
            self.focus == Focus::Export,
        )
        .on_press_maybe((!self.writing).then_some(M::Export));
        let line = row![
            identity,
            ui.text(meta).size(12).color(ui.p.muted),
            space().width(Fill),
            compare,
            export
        ]
        .align_y(Center)
        .spacing(12);
        container(line).width(Fill).center_y(54).into()
    }

    fn detail_action(&self, ui: Ui, k: Metric) -> View<'static> {
        let line = row![
            ui.icon("info", 15., ui.p.blue),
            ui.bold(ui.t("browser_raw")).size(12)
        ]
        .spacing(6)
        .align_y(Center);
        ui.action(line, Kind::Link)
            .padding([3, 2])
            .on_press(M::Detail(k))
            .style(styled(ui, Kind::Link, self.focus == Focus::Detail(k)))
            .into()
    }

    fn inspector(&self, ui: Ui, r: &Record, k: Metric) -> View<'static> {
        let stats = &r.stats[&k];
        let mut headline = row![reading(ui, r, k), space().width(Fill)]
            .align_y(Center)
            .width(Fill);
        if let Some(n) = r.fish_mib(k) {
            headline = headline.push(self.fish(ui, 0, n, 80.));
        }
        let title = row![
            ui.heading(label(ui, k)).width(Fill),
            tag(
                ui,
                format!("n = {}", stats.n),
                if stats.eligible { ui.p.sea } else { ui.p.muted }
            )
        ]
        .spacing(8)
        .align_y(Center);
        let mut card = column![title, headline].spacing(8).width(Fill);
        if stats.n > 0 {
            let range = format!(
                "{}   ·   {} {}",
                ui.t("studio_median"),
                ui.t("browser_range"),
                format::range(r, k, ui.lang)
            );
            card = card.push(ui.text(range).size(12).color(ui.p.muted));
        }
        if !stats.eligible {
            card = card.push(
                ui.text(
                    ui.lang
                        .render("browser_trial_short", &[("n", &stats.n.to_string())]),
                )
                .size(12)
                .color(ui.p.coral),
            );
        } else if stats.median == Some(0.) {
            card = card.push(
                ui.text(ui.t("browser_measured_zero"))
                    .size(12)
                    .color(ui.p.sea),
            );
        }
        card = card
            .push(chart::trace(
                ui,
                r,
                k,
                self.samples,
                self.data().trace_page,
                self.focus,
            ))
            .push(self.detail_action(ui, k))
            .push(ui.rule())
            .push(ui.bold(format::source(k, ui.lang, r.is_pilot())).size(12))
            .push(
                ui.text(format::definition(k, ui.lang, r.is_pilot()))
                    .size(12)
                    .color(ui.p.muted),
            );
        let note = match Stage::of(k) {
            _ if r.is_pilot() => "browser_pilot_summary",
            Stage::Closed => "browser_closed_hint",
            Stage::Running => "browser_no_process_hint",
            Stage::Uninstall => "browser_uninstall_hint",
            Stage::Install => "browser_storage_hint",
            Stage::Download => "browser_installer_hint",
        };
        card = card
            .push(ui.text(ui.t(note)).size(12).color(ui.p.muted))
            .push(ui.mono(k.key()).size(11).color(ui.p.muted));
        container(card)
            .width(Fill)
            .padding([12, 14])
            .style(move |_| band(ui))
            .into()
    }

    fn evidence(&self, ui: Ui, r: &Record) -> View<'static> {
        let info = format!(
            "{}   ·   {}   ·   {} {}",
            r.series.scenario_id,
            r.series.channel,
            ui.t("browser_profile"),
            &r.series.profile_sha256[..10]
        );
        let id = format!("{}   ·   {}…", ui.t("browser_identity"), &r.id[..16]);
        let actions = row![
            ui.mono(id).size(11).color(ui.p.muted),
            ui.button(ui.t("browser_copy_id"), Kind::Ghost)
                .style(styled(ui, Kind::Ghost, self.focus == Focus::Copy))
                .on_press(M::Copy),
            space().width(Fill),
            ui.button(ui.t("browser_method"), Kind::Link)
                .style(styled(ui, Kind::Link, self.focus == Focus::Method))
                .on_press(M::Route(Route::Methodology))
        ]
        .spacing(8)
        .align_y(Center);
        let mut footer = column![ui.text(info).size(12).color(ui.p.muted), actions].spacing(3);
        if r.is_pilot() {
            footer = footer.push(
                ui.mono(format!("MSI SHA-256   {}", r.series.artifact_sha256))
                    .size(11)
                    .color(ui.p.muted),
            );
            footer = footer.push(
                ui.text(ui.t("browser_pilot_limits"))
                    .size(12)
                    .color(ui.p.muted),
            );
        }
        if r.series.version.len() > 12 {
            footer = footer.push(ui.mono(&r.series.version).size(11));
        }
        container(footer).width(Fill).padding([7, 6]).into()
    }

    pub(super) fn report(&self, ui: Ui) -> View<'_> {
        let data = self.data();
        let Some(record) = data.active() else {
            return self.empty(ui, false);
        };
        let k = data.report;
        let mut left = column![].width(Fill);
        let mut previous = None;
        for metric in data.report_keys() {
            let stage = Stage::of(metric);
            left = left.push(table_row(
                ui,
                record,
                Some(metric),
                previous != Some(stage),
                self.focus,
                k,
            ));
            previous = Some(stage);
        }
        left = left.push(self.evidence(ui, record));
        // The last eight pixels of each data row are reserved for the rail.
        // Keeping it inside the row avoids shifting values under the sticky header.
        let rail = scrollable::Scrollbar::new().width(5).scroller_width(5);
        let rows = scroll(ui, left)
            .direction(scrollable::Direction::Vertical(rail))
            .id(SCROLL)
            .height(Fill);
        let table = column![table_row(ui, record, None, false, self.focus, k), rows].height(Fill);
        let right = scroll(ui, self.inspector(ui, record, k))
            .height(Fill)
            .id(DETAIL);
        let body = row![
            container(table).width(Length::FillPortion(60)).height(Fill),
            container(right)
                .width(Length::FillPortion(40))
                .height(Fill)
                .style(move |_| band(ui))
        ]
        .spacing(14)
        .width(Fill)
        .height(Fill);
        let count = format::count(record.measured(), record.series.trials.len(), ui.lang);
        let footer = row![
            ui.text(self.provenance(ui)).color(ui.p.muted).size(12),
            ui.text(ui.lang.render("browser_run_count", &[("n", &count)]))
                .size(12)
                .color(ui.p.muted),
            space().width(Fill),
            ui.text(ui.t("browser_eligible_hint"))
                .size(12)
                .color(ui.p.muted)
        ]
        .spacing(16)
        .align_y(Center);
        column![
            self.report_header(ui, record),
            steps(ui, data.stages(), Stage::of(k), self.focus),
            space().height(10),
            body,
            ui.rule(),
            container(footer).width(Fill).center_y(32)
        ]
        .width(Fill)
        .height(Fill)
        .into()
    }
}
