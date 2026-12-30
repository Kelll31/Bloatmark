use super::{
    Focus, Message as M, SCROLL, State, View, Workspace,
    controls::{
        app_mark, band, compact, icon_action, input, meter, picker, ring, scroll, styled, tag,
    },
    format,
    model::{Collection, PAGE, PILOT_METRICS, Sort, Stage},
};
use crate::{
    Route,
    ui::{Kind, Ui},
};
use bloatmark_core::Metric;
use iced::{
    Background, Border, Center, Fill, Length, Right,
    widget::{column, container, row, space, tooltip},
};

const HEADLINES: [Metric; 6] = [
    Metric::Resident,
    Metric::Installed,
    Metric::Cpu,
    Metric::Program,
    Metric::Download,
    Metric::ClosedResident,
];

pub(super) fn headlines(pilot: bool) -> &'static [Metric] {
    if pilot { &PILOT_METRICS } else { &HEADLINES }
}

fn checkbox(ui: Ui, chosen: bool) -> View<'static> {
    let content: View<'static> = if chosen {
        ui.icon("tick", 13., ui.p.ink).into()
    } else {
        space().into()
    };
    container(content)
        .center_x(15)
        .center_y(15)
        .style(move |_| container::Style {
            background: chosen.then_some(Background::Color(ui.p.sun)),
            border: Border {
                width: if !ui.dark || !chosen { 1. } else { 0. },
                color: if chosen { ui.p.ink } else { ui.p.control },
                radius: 3.into(),
            },
            ..Default::default()
        })
        .into()
}

fn filter_options(ui: Ui, values: &[String], profile: bool) -> Vec<(Option<String>, String)> {
    let mut options = vec![(
        None,
        ui.t(if profile {
            "browser_all_profiles"
        } else {
            "browser_all_scenarios"
        })
        .into(),
    )];
    options.extend(values.iter().map(|value| {
        let label = if profile {
            format!("{} · {}", ui.t("browser_profile"), &value[..10])
        } else {
            value.clone()
        };
        (Some(value.clone()), label)
    }));
    options
}

/// Active and secondary columns always describe distinct metrics.
pub(super) fn fields(metric: Metric, pilot: bool) -> [(Sort, u16); 6] {
    use Sort::*;
    let mut rest = [
        Metric::Installed,
        Metric::Cpu,
        if pilot {
            Metric::Launch
        } else {
            Metric::Program
        },
        Metric::Resident,
    ]
    .into_iter()
    .filter(|k| *k != metric);
    [
        (Name, 16),
        (Version, 13),
        (Value(rest.next().unwrap()), 15),
        (Value(metric), 26),
        (Value(rest.next().unwrap()), 14),
        (Value(rest.next().unwrap()), 16),
    ]
}

fn sort_label(ui: Ui, data: &Collection, key: Sort, focus: Focus) -> View<'static> {
    let mut label = match key {
        Sort::Name => ui.t("browser_app"),
        Sort::Version => ui.t("browser_version"),
        Sort::Value(k) => format::short(k, ui.lang),
    }
    .to_owned();
    let active = data.order == key;
    if active {
        label.push_str(if data.descending { " ↓" } else { " ↑" });
    }
    let mut text = ui
        .bold(label)
        .size(12)
        .color(if active { ui.p.blue } else { ui.p.muted })
        .width(Fill);
    if matches!(key, Sort::Value(_)) {
        text = text.align_x(Right);
    }
    ui.action(text.align_y(Center).height(Fill), Kind::Ghost)
        .padding(0)
        .height(28)
        .width(Fill)
        .style(styled(ui, Kind::Ghost, focus == Focus::Sort(key)))
        .on_press(M::Sort(key))
        .into()
}

fn row_value(ui: Ui, data: &Collection, id: usize, key: Sort) -> View<'static> {
    let record = &data.rows[id];
    match key {
        Sort::Name => row![
            app_mark(ui, 23., record.is_pilot()),
            ui.bold(record.name()).color(ui.p.blue)
        ]
        .align_y(Center)
        .spacing(8)
        .into(),
        Sort::Version if record.series.version.len() > 12 => {
            let detail = container(ui.mono(&record.series.version).size(12).width(310))
                .padding(8)
                .style(move |_| band(ui));
            tooltip(
                ui.mono(record.version()).size(12),
                detail,
                tooltip::Position::Bottom,
            )
            .into()
        }
        Sort::Version => ui.mono(record.version()).into(),
        Sort::Value(metric) => {
            let value = record.median(metric);
            let text = format::display(metric, value, ui.lang, false);
            let color = if value.is_none() {
                ui.p.muted
            } else {
                ui.p.text
            };
            if metric == data.metric
                && let Some(n) = value
            {
                row![
                    meter(ui, data.scale, n, false),
                    ui.mono(text).color(color).size(12).width(94).align_x(Right)
                ]
                .spacing(8)
                .align_y(Center)
                .width(Fill)
                .into()
            } else {
                ui.mono(text).color(color).align_x(Right).width(Fill).into()
            }
        }
    }
}

fn table_line(ui: Ui, data: &Collection, index: Option<usize>, focus: Focus) -> View<'static> {
    let mut cells = row![].align_y(Center).spacing(12).width(Fill);
    for (field, weight) in fields(data.metric, data.is_pilot()) {
        let item = match index {
            Some(id) => row_value(ui, data, id, field),
            None => sort_label(ui, data, field, focus),
        };
        cells = cells.push(container(item).width(Length::FillPortion(weight)));
    }
    let count: View<'static> = match index {
        Some(id) => {
            let stat = &data.rows[id].stats[&data.metric];
            ui.mono(stat.n.to_string())
                .size(12)
                .align_x(Right)
                .width(32)
                .color(if stat.eligible { ui.p.sea } else { ui.p.muted })
                .into()
        }
        None => ui
            .bold("n")
            .size(12)
            .color(ui.p.muted)
            .width(32)
            .align_x(Right)
            .into(),
    };
    let arrow: View<'_> = if index.is_some() {
        ui.icon("arrow", 14., ui.p.muted).into()
    } else {
        space().width(14).into()
    };
    cells = cells.push(count).push(arrow);
    let checked = index.is_some_and(|id| data.chosen.contains(&id));
    let focused = index.is_some_and(|id| focus == Focus::Row(id));
    let body = if let Some(id) = index {
        let check = ui
            .action(
                container(checkbox(ui, checked))
                    .center_x(Fill)
                    .center_y(Fill),
                Kind::Ghost,
            )
            .padding(0)
            .width(26)
            .height(33)
            .on_press(M::Select(id));
        let report = ui
            .action(container(cells).width(Fill).center_y(Fill), Kind::Ghost)
            .padding(0)
            .height(35)
            .width(Fill)
            .on_press(M::Report(id));
        row![check, report]
    } else {
        row![space().width(26), cells]
    };
    let strip = container(body.align_y(Center).spacing(10))
        .padding([0, 8])
        .width(Fill)
        .style(move |_| {
            if index.is_none() {
                return band(ui);
            }
            container::Style {
                background: checked.then_some(Background::Color(ui.p.selected)),
                border: ring(ui, focused, 1.),
                ..Default::default()
            }
        });
    column![strip, ui.rule()].width(Fill).into()
}

impl State {
    fn index_heading(&self, ui: Ui) -> View<'static> {
        let data = self.data();
        let mut line = row![ui.title(ui.t("browser_index"))]
            .align_y(Center)
            .spacing(12)
            .width(Fill);
        if let Some(first) = data.rows.first() {
            let profile = data
                .profile
                .as_ref()
                .or_else(|| (data.profiles.len() == 1).then(|| &data.profiles[0]));
            let scenario = data
                .scenario
                .as_ref()
                .or_else(|| (data.scenarios.len() == 1).then(|| &data.scenarios[0]));
            let mut pieces = Vec::new();
            if data.rows.iter().all(|r| r.series.arch == first.series.arch) {
                pieces.push(first.series.arch.as_str());
            }
            let label = profile.map_or_else(
                || ui.t("browser_all_profiles").to_owned(),
                |p| format!("{} {}", ui.t("browser_profile"), &p[..8]),
            );
            pieces.push(&label);
            pieces.push(scenario.map_or_else(|| ui.t("browser_all_scenarios"), String::as_str));
            line = line
                .push(tag(
                    ui,
                    format::count(data.visible.len(), data.rows.len(), ui.lang),
                    ui.p.muted,
                ))
                .push(ui.text(pieces.join("   /   ")).size(12).color(ui.p.muted));
        }
        line = line.push(space().width(Fill));
        if !data.rows.is_empty() {
            if let Some(target) = self.workspace_target() {
                let mode = ui.t(if target == Workspace::Local {
                    "browser_local"
                } else {
                    "browser_pilot_open"
                });
                line = line.push(
                    ui.button(mode, Kind::Ghost)
                        .style(styled(ui, Kind::Ghost, self.focus == Focus::Workspace))
                        .on_press(M::Workspace(target)),
                );
            }
            if self.loader.is_some() {
                line = line.push(
                    ui.button(ui.t("browser_open"), Kind::Secondary)
                        .style(styled(ui, Kind::Secondary, self.focus == Focus::Folder))
                        .on_press_maybe((!self.reading).then_some(M::Load(None))),
                );
            }
        }
        container(line).width(Fill).center_y(52).into()
    }

    /// The empty catalog previews the exact built-in measurements without
    /// merging them into the operator's catalog or falling back to fixtures.
    fn pilot_preview(&self, ui: Ui) -> View<'static> {
        let title = row![app_mark(ui, 23., true), ui.bold("7-Zip")]
            .spacing(8)
            .align_y(Center);
        let Some(pilot) = &self.pilot else {
            return column![
                title.push(tag(ui, ui.t("browser_pilot_pending"), ui.p.muted)),
                ui.text(ui.t("browser_pilot_wait")).color(ui.p.muted),
            ]
            .spacing(12)
            .width(Fill)
            .into();
        };
        let title = title
            .push(tag(ui, ui.t("browser_pilot_badge"), ui.p.blue))
            .push(space().width(Fill))
            .push(
                ui.button(ui.t("browser_pilot_open"), Kind::Primary)
                    .style(styled(ui, Kind::Primary, self.focus == Focus::Workspace))
                    .on_press(M::Workspace(Workspace::Pilot)),
            );
        let a = &pilot.rows[0];
        let b = &pilot.rows[1];
        let mut preview = column![title, space().height(4)].width(Fill).spacing(5);
        let headers = row![
            ui.text(ui.t("report_metric"))
                .size(12)
                .color(ui.p.muted)
                .width(Fill),
            ui.mono(a.version())
                .size(12)
                .color(ui.p.blue)
                .align_x(Right)
                .width(92),
            ui.mono(b.version())
                .size(12)
                .color(ui.p.gold)
                .align_x(Right)
                .width(92),
        ]
        .align_y(Center)
        .spacing(10);
        preview = preview.push(headers).push(ui.rule());
        for metric in [
            Metric::Installed,
            Metric::Launch,
            Metric::Resident,
            Metric::Cpu,
        ] {
            let value = |r: &super::model::Record| {
                ui.mono(format::display(metric, r.median(metric), ui.lang, false))
                    .width(92)
                    .align_x(Right)
                    .size(12)
            };
            preview = preview.push(
                row![
                    ui.text(format::short(metric, ui.lang)).width(Fill),
                    value(a),
                    value(b)
                ]
                .align_y(Center)
                .spacing(10),
            );
        }
        preview
            .push(
                ui.text(ui.t("browser_pilot_preview"))
                    .size(12)
                    .color(ui.p.muted),
            )
            .into()
    }

    pub(super) fn starting_point(&self, ui: Ui) -> View<'static> {
        let compact = compact(ui);
        let mut actions = row![].align_y(Center).spacing(10);
        if self.loader.is_some() {
            actions = actions.push(
                icon_action(
                    ui,
                    "list",
                    ui.t("browser_open"),
                    if self.pilot_available() {
                        Kind::Secondary
                    } else {
                        Kind::Primary
                    },
                    self.focus == Focus::Folder,
                )
                .on_press_maybe((!self.reading).then_some(M::Load(None))),
            );
        }
        let lab = icon_action(
            ui,
            "pc",
            ui.t("browser_lab"),
            Kind::Secondary,
            self.focus == Focus::Lab,
        )
        .on_press(M::Route(Route::Lab));
        actions = actions.push(lab);
        let mut setup = column![
            ui.heading(ui.t("browser_empty"))
                .size(if compact { 18 } else { 20 }),
            ui.text(ui.t(if self.loader.is_some() {
                "browser_first_hint"
            } else {
                "browser_first_no_loader"
            }))
            .color(ui.p.muted),
            actions,
        ]
        .spacing(14)
        .width(Fill);
        if self.loader.is_some() {
            setup = setup.push(
                ui.text(ui.t("studio_index_drop_hint"))
                    .size(12)
                    .color(ui.p.muted),
            );
        }
        let side = container(self.pilot_preview(ui))
            .width(Length::FillPortion(46))
            .padding([12, 16])
            .style(move |_| band(ui));
        let top = row![container(setup).width(Length::FillPortion(54)), side]
            .align_y(Center)
            .spacing(24);
        let sub = row![
            ui.heading(ui.t("browser_guide")),
            space().width(Fill),
            ui.button(ui.t("browser_method"), Kind::Link)
                .style(styled(ui, Kind::Link, self.focus == Focus::Method))
                .on_press(M::Route(Route::Methodology))
        ]
        .align_y(Center);
        let mut guide = column![container(sub).center_y(42).width(Fill), ui.rule()];
        for stage in Stage::ALL {
            let k = stage.metrics()[0];
            let title = row![
                ui.icon(stage.icon(), 16., ui.p.muted),
                ui.bold(stage.label(ui.lang))
            ]
            .align_y(Center)
            .spacing(9)
            .width(132);
            let line = row![
                title,
                ui.text(format::caption(k, ui.lang))
                    .size(13)
                    .width(Length::FillPortion(34)),
                ui.text(if stage == Stage::Closed {
                    ui.t("browser_guide_closed")
                } else {
                    format::definition(k, ui.lang, false)
                })
                .color(ui.p.muted)
                .size(12)
                .width(Length::FillPortion(66)),
            ]
            .align_y(Center)
            .spacing(14);
            guide = guide
                .push(
                    container(line)
                        .width(Fill)
                        .padding([if compact { 7 } else { 12 }, 6]),
                )
                .push(ui.rule());
        }
        let body = column![
            self.index_heading(ui),
            ui.rule(),
            container(top)
                .padding([if compact { 12 } else { 20 }, 0])
                .width(Fill),
            guide,
            space().height(10)
        ]
        .width(Fill);
        scroll(ui, body).id(SCROLL).height(Fill).into()
    }

    fn filters(&self, ui: Ui) -> View<'static> {
        let c = self.data();
        let query = input(
            ui,
            &c.query,
            false,
            self.focus == Focus::Query,
            c.visible.first().copied().map(M::Report),
        );
        let metrics = headlines(self.is_pilot())
            .iter()
            .map(|&k| (k, format::short(k, ui.lang).to_owned()))
            .collect();
        let select = picker(
            ui,
            metrics,
            c.metric,
            M::Metric,
            Length::Fixed(177.),
            self.focus == Focus::Metric,
        );
        let order = ui.t(if c.descending {
            "browser_descending"
        } else {
            "browser_ascending"
        });
        let direction = if c.descending { "↓" } else { "↑" };
        let reverse = ui
            .action(
                container(ui.text(format!("{direction}  {order}")))
                    .center_x(Fill)
                    .center_y(Fill),
                Kind::Secondary,
            )
            .width(164)
            .padding([4, 8])
            .style(styled(ui, Kind::Secondary, self.focus == Focus::Order))
            .on_press(M::Sort(c.order));
        let expanded =
            self.filters_open || c.only_eligible || c.profile.is_some() || c.scenario.is_some();
        let kind = if expanded {
            Kind::Selected
        } else {
            Kind::Secondary
        };
        let open = ui
            .button(ui.t("browser_filters"), kind)
            .style(styled(ui, kind, self.focus == Focus::Filters))
            .on_press(M::Filters);
        let mut bar = column![
            row![query, select, reverse, open]
                .align_y(Center)
                .spacing(8)
        ]
        .width(Fill)
        .spacing(8);
        if self.filters_open {
            let profile = picker(
                ui,
                filter_options(ui, &c.profiles, true),
                c.profile.clone(),
                M::Profile,
                Fill,
                self.focus == Focus::Profile,
            );
            let scenario = picker(
                ui,
                filter_options(ui, &c.scenarios, false),
                c.scenario.clone(),
                M::Scenario,
                Fill,
                self.focus == Focus::Scenario,
            );
            let eligible = ui
                .action(
                    row![
                        checkbox(ui, c.only_eligible),
                        ui.text(ui.t("browser_eligible"))
                    ]
                    .spacing(8)
                    .align_y(Center),
                    Kind::Ghost,
                )
                .style(styled(ui, Kind::Ghost, self.focus == Focus::Eligible))
                .on_press(M::Eligible);
            let reset = ui
                .button(ui.t("studio_reset_filters"), Kind::Link)
                .style(styled(ui, Kind::Link, self.focus == Focus::Reset))
                .on_press(M::Clear);
            bar = bar.push(
                row![profile, scenario, eligible, reset]
                    .align_y(Center)
                    .spacing(12),
            );
        }
        bar.into()
    }

    fn tray(&self, ui: Ui) -> View<'static> {
        let data = self.data();
        let mut versions = row![].align_y(Center).spacing(8);
        for (i, &id) in data.chosen.iter().enumerate() {
            let line = row![
                ui.bold(if i == 0 { "A" } else { "B" }).color(if i == 0 {
                    ui.p.blue
                } else {
                    ui.p.gold
                }),
                ui.text(data.rows[id].caption()),
                ui.icon("close", 13., ui.p.muted),
            ]
            .align_y(Center)
            .spacing(7);
            if i == 1 {
                versions = versions.push(ui.text("→").color(ui.p.muted));
            }
            versions = versions.push(
                ui.action(line, Kind::Ghost)
                    .style(styled(ui, Kind::Ghost, self.focus == Focus::Unpin(id)))
                    .on_press(M::Select(id))
                    .padding([3, 5]),
            );
        }
        if data.chosen.len() < 2 {
            versions = versions.push(
                ui.text(ui.t(if data.chosen.is_empty() {
                    "browser_index_hint"
                } else {
                    "studio_index_select_second"
                }))
                .size(12)
                .color(ui.p.muted),
            );
        }
        let compare = ui
            .button(ui.t("browser_compare_go"), Kind::Primary)
            .style(styled(ui, Kind::Primary, self.focus == Focus::Tray))
            .on_press_maybe((data.chosen.len() == 2).then_some(M::Route(Route::Compare)));
        let coverage = format!("{} {}", ui.t("browser_eligible_count"), data.eligible_count);
        let line = row![
            versions,
            space().width(Fill),
            ui.text(coverage).size(12).color(ui.p.muted),
            compare
        ]
        .spacing(16)
        .align_y(Center)
        .width(Fill);
        container(line).width(Fill).center_y(48).into()
    }

    pub(super) fn index(&self, ui: Ui) -> View<'_> {
        let data = self.data();
        let mut page = column![self.index_heading(ui)].width(Fill);
        if data.rows.is_empty() {
            return self.starting_point(ui);
        }
        page = page
            .push(self.filters(ui))
            .push(space().height(10))
            .push(ui.rule())
            .push(table_line(ui, data, None, self.focus));
        for &id in data.visible.iter().skip(data.page * PAGE).take(PAGE) {
            page = page.push(table_line(ui, data, Some(id), self.focus));
        }
        if data.visible.is_empty() {
            page = page.push(
                container(
                    row![
                        ui.heading(ui.t("browser_match")),
                        ui.button(ui.t("studio_clear_filters"), Kind::Secondary)
                            .style(styled(ui, Kind::Secondary, self.focus == Focus::Clear))
                            .on_press(M::Clear)
                    ]
                    .align_y(Center)
                    .spacing(12),
                )
                .center_x(Fill)
                .padding([20, 0]),
            );
        }
        let pages = data.visible.len().div_ceil(PAGE);
        if pages > 1 {
            let nav = row![
                ui.button(ui.t("browser_previous"), Kind::Ghost)
                    .style(styled(ui, Kind::Ghost, self.focus == Focus::PagePrev))
                    .on_press_maybe(data.page.checked_sub(1).map(M::Page)),
                ui.mono(format!("{} / {}", data.page + 1, pages)),
                ui.button(ui.t("browser_next"), Kind::Ghost)
                    .style(styled(ui, Kind::Ghost, self.focus == Focus::PageNext))
                    .on_press_maybe((data.page + 1 < pages).then_some(M::Page(data.page + 1))),
            ]
            .align_y(Center)
            .spacing(8);
            page = page.push(container(nav).center_x(Fill).padding([8, 0]));
        }
        let inline = data.comparison.is_some() && data.visible.len() <= 3;
        if inline {
            page = page.push(self.tray(ui)).push(self.summary(ui));
        }
        let workspace = self.workspace;
        let results = scroll(ui, page)
            .id(SCROLL)
            .height(Fill)
            .on_scroll(move |v| M::Scrolled(workspace, v.absolute_offset().y));
        if inline {
            results.into()
        } else {
            column![results, ui.rule(), self.tray(ui)]
                .height(Fill)
                .width(Fill)
                .into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_repeated_metrics_on_any_layout() {
        for (pilot, &metric) in [false, true]
            .into_iter()
            .flat_map(|pilot| headlines(pilot).iter().map(move |m| (pilot, m)))
        {
            let mut seen = std::collections::BTreeSet::new();
            for (field, _) in fields(metric, pilot) {
                if let Sort::Value(k) = field {
                    assert!(seen.insert(k));
                    if pilot {
                        assert!(PILOT_METRICS.contains(&k));
                    }
                }
            }
            assert!(seen.contains(&metric));
        }
    }
}
