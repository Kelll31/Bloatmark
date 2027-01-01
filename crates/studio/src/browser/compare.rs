use super::{
    Focus, Message as M, SCROLL, State, View,
    controls::{
        app_mark, band, compact, icon_action, meter, picker, row_style, scroll, styled, tag,
    },
    format,
    model::{Changes, Collection, PILOT_METRICS, Record, Scale, Stage},
};
use crate::{
    Route,
    ui::{Kind, Ui},
};
use bloatmark_core::{Change, Comparison, ComparisonRow, Metric, Unit};
use iced::{
    Center, Fill, Length, Right,
    widget::{column, container, row, space, tooltip},
};

/// PublicSeries::view stores the profile hash in image_sha256 and derives
/// lab_profile from its prefix. They describe the same public field.
fn mismatch(ui: Ui, cmp: &Comparison) -> View<'static> {
    let mut list = column![
        ui.bold(ui.t("browser_incompatible")).color(ui.p.coral),
        ui.text(ui.t("studio_index_incompatible"))
            .size(14)
            .color(ui.p.muted)
    ]
    .spacing(8)
    .width(Fill);
    for diff in &cmp.differences {
        let key = match diff.field.as_str() {
            "lab_profile" => continue,
            "image_sha256" => "browser_profile_short",
            "method_id" => "report_method",
            "scenario_id" => "browser_scenario",
            "arch" => "browser_arch",
            "channel" => "browser_channel",
            "collector_version" => "browser_collector",
            "install_scope" => "browser_scope",
            "unsupported_method" => "browser_unsupported",
            _ => "",
        };
        let key = if key.is_empty() {
            diff.field.as_str()
        } else {
            ui.t(key)
        };
        let title = ui.bold(key).size(14).width(Fill);
        let field = |tag: &str, value: &str| {
            // Keep the full hash available, including distinguishing suffixes.
            let value = if value.len() == 64 {
                value
                    .as_bytes()
                    .chunks(8)
                    .map(|p| std::str::from_utf8(p).unwrap())
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                value.to_owned()
            };
            ui.mono(format!("{tag}   {value}")).size(12).width(Fill)
        };
        let a = field("A", &diff.base);
        let b = field("B", &diff.candidate);
        let row: View<'_> = row![title, a, b].spacing(12).into();
        list = list.push(row);
    }
    container(list).padding([10, 0]).width(Fill).into()
}

fn measurement(ui: Ui, r: &Record, k: Metric, scale: Scale, candidate: bool) -> View<'static> {
    let stat = &r.stats[&k];
    let value = format::display(k, stat.median, ui.lang, false);
    let mut group = row![].align_y(Center).spacing(6).width(Fill);
    if let Some(n) = stat.median {
        group = group.push(meter(ui, scale, n, candidate));
    } else {
        group = group.push(space().width(Fill));
    }
    let width = if compact(ui) { 84 } else { 95 };
    let size = if value.chars().count() > 11 { 11 } else { 12 };
    group
        .push(ui.mono(value).width(width).align_x(Right).size(size).color(
            if stat.median.is_some() {
                ui.p.text
            } else {
                ui.p.muted
            },
        ))
        .into()
}

fn relative(ui: Ui, diff: &ComparisonRow) -> String {
    match diff.change {
        _ if diff.unit == Unit::BasisPoints => "—".to_owned(),
        Change::Appeared => ui.t("browser_added").to_owned(),
        Change::Unchanged if diff.percent.is_some() => "0%".to_owned(),
        Change::Unchanged => ui.t("report_same").to_owned(),
        _ => format::relative(diff, ui.lang),
    }
}

fn line(
    ui: Ui,
    data: &Collection,
    cmp: &Comparison,
    k: Option<Metric>,
    label: bool,
    focus: Focus,
    inline: bool,
) -> View<'static> {
    let tight = compact(ui);
    let width = Length::FillPortion;
    let h = if inline {
        if tight { 23 } else { 30 }
    } else if tight {
        27
    } else {
        34
    };
    let head = |text: &str| ui.bold(text).size(12).color(ui.p.muted);
    let mut cells = row![]
        .align_y(Center)
        .spacing(if tight { 10 } else { 16 })
        .width(Fill);
    let phase: View<'static> = if let Some(metric) = k {
        let text = if label {
            Stage::of(metric).label(ui.lang)
        } else {
            ""
        };
        ui.text(text).size(12).color(ui.p.muted).into()
    } else {
        head(ui.t("browser_phase")).into()
    };
    let name: View<'static> = if let Some(metric) = k {
        let title = if metric == Metric::ClosedResident {
            ui.t("browser_short_closed")
        } else {
            metric.title(ui.lang)
        };
        ui.text(title).size(if tight { 12 } else { 13 }).into()
    } else {
        head(ui.t("report_metric")).into()
    };
    cells = cells
        .push(container(phase).width(if tight { 79 } else { 98 }))
        .push(container(name).width(width(27)));
    let scale = k.map_or_else(Scale::default, |metric| {
        data.chosen
            .iter()
            .filter_map(|&i| data.rows[i].median(metric))
            .collect()
    });
    for (side, &id) in data.chosen.iter().enumerate() {
        let r = &data.rows[id];
        let value: View<'static> = if let Some(metric) = k {
            measurement(ui, r, metric, scale, side == 1)
        } else {
            let tag = if side == 0 { "A" } else { "B" };
            head(&format!("{tag}   ·   {}", r.caption()))
                .color(if side == 0 { ui.p.blue } else { ui.p.gold })
                .align_x(Right)
                .width(Fill)
                .into()
        };
        cells = cells.push(container(value).width(width(22)));
    }
    let result = k.and_then(|m| cmp.metrics.get(&m));
    if cmp.compatible {
        let (amount, percent): (View<'_>, View<'_>) = if let Some(metric) = k {
            let color = change_color(ui, result);
            let amount = format::display(metric, result.and_then(|r| r.delta), ui.lang, true);
            let percent = result
                .map(|r| relative(ui, r))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "—".into());
            (
                ui.mono(amount)
                    .size(12)
                    .color(color)
                    .width(Fill)
                    .align_x(Right)
                    .into(),
                ui.text(percent)
                    .size(12)
                    .color(color)
                    .width(Fill)
                    .align_x(Right)
                    .into(),
            )
        } else {
            (
                head("B − A").width(Fill).align_x(Right).into(),
                head(ui.t("browser_rel")).width(Fill).align_x(Right).into(),
            )
        };
        cells = cells
            .push(container(amount).width(width(13)))
            .push(container(percent).width(width(12)));
    }
    let status: View<'_> = if let Some(metric) = k {
        let counts = data
            .chosen
            .iter()
            .map(|&id| data.rows[id].stats[&metric].n)
            .collect::<Vec<_>>();
        let count = format!("{} / {}", counts[0], counts[1]);
        let text = if counts == [0, 0] {
            ui.t("browser_no_data").to_owned()
        } else if cmp.compatible && result.is_some_and(overlapping_change) {
            ui.t("browser_overlap").to_owned()
        } else {
            count
        };
        let color = if counts.iter().any(|&v| v < 3) && counts != [0, 0] {
            ui.p.coral
        } else {
            ui.p.muted
        };
        ui.text(text)
            .size(if tight { 11 } else { 12 })
            .color(color)
            .width(Fill)
            .align_x(Right)
            .into()
    } else {
        head(&format!("{}  ·  n A/B", ui.t("browser_coverage")))
            .width(Fill)
            .align_x(Right)
            .into()
    };
    cells = cells.push(container(status).width(if tight { 150 } else { 185 }));
    let body: View<'_> = if let Some(metric) = k {
        ui.action(container(cells).center_y(Fill).width(Fill), Kind::Ghost)
            .height(h)
            .width(Fill)
            .padding([0, 8])
            .style(row_style(ui, false, focus == Focus::Detail(metric)))
            .on_press(M::Detail(metric))
            .into()
    } else {
        container(cells)
            .center_y(27)
            .width(Fill)
            .padding([0, 8])
            .style(move |_| band(ui))
            .into()
    };
    column![body, ui.rule()].width(Fill).into()
}

fn controls(ui: Ui, data: &Collection, cmp: &Comparison, focus: Focus) -> View<'static> {
    let phases = std::iter::once((None, ui.t("browser_all_phases").to_owned()))
        .chain(
            data.stages()
                .iter()
                .copied()
                .map(|stage| (Some(stage), stage.label(ui.lang).to_owned())),
        )
        .collect();
    let mut filters = row![ui.title(ui.t("browser_compare")), space().width(Fill)]
        .width(Fill)
        .align_y(Center)
        .spacing(8);
    if cmp.compatible {
        let changes = Changes::ALL
            .into_iter()
            .map(|change| (change, change.label(ui.lang).to_owned()))
            .collect();
        filters = filters.push(picker(
            ui,
            changes,
            data.changes,
            M::Changes,
            Length::Fixed(205.),
            focus == Focus::Changes,
        ));
    }
    let back = icon_action(
        ui,
        "list",
        ui.t("browser_index"),
        Kind::Secondary,
        focus == Focus::Back,
    )
    .on_press(M::Route(Route::Index));
    filters = filters
        .push(picker(
            ui,
            phases,
            data.phase,
            M::Phase,
            Length::Fixed(150.),
            focus == Focus::Phase,
        ))
        .push(back);
    container(filters).width(Fill).center_y(52).into()
}

fn overlapping_change(row: &ComparisonRow) -> bool {
    // Keep n visible on identical rows, including the pilot's idle I/O.
    row.ranges_overlap && row.delta.is_some_and(|d| d != 0.)
}

/// Overlapping observations never read as an improvement or a regression.
pub(super) fn change_color(ui: Ui, row: Option<&ComparisonRow>) -> iced::Color {
    match row.map(|r| &r.change) {
        _ if row.is_some_and(overlapping_change) => ui.p.text,
        Some(Change::Increased | Change::Appeared) => ui.p.coral,
        Some(Change::Decreased) => ui.p.sea,
        _ => ui.p.muted,
    }
}

fn insights(ui: Ui, cmp: &Comparison, focus: Focus, pilot: bool) -> View<'static> {
    let mut section = column![].width(Fill).spacing(8);
    if cmp.compatible {
        if let Some(metric) = cmp.leading_change() {
            let text = format!(
                "{}   ·   {}",
                metric.title(ui.lang),
                format::relative(&cmp.metrics[&metric], ui.lang)
            );
            section = section
                .push(
                    row![
                        ui.bold(ui.t("browser_largest")),
                        ui.button(text, Kind::Link)
                            .style(styled(ui, Kind::Link, focus == Focus::Highlight(metric)))
                            .on_press(M::Detail(metric))
                    ]
                    .align_y(Center)
                    .spacing(12),
                )
                .push(
                    ui.text(ui.t("browser_rank_rule"))
                        .size(12)
                        .color(ui.p.muted),
                );
        }
        section = section.push(ui.text(ui.t("report_formula")).size(12).color(ui.p.muted));
        if cmp.metrics.values().any(overlapping_change) {
            section = section.push(
                ui.text(ui.t("studio_index_overlap_hint"))
                    .size(12)
                    .color(ui.p.muted),
            );
        }
        if [Metric::Autoruns, Metric::Services].into_iter().any(|k| {
            cmp.metrics
                .get(&k)
                .is_some_and(|r| matches!(r.change, Change::Appeared))
        }) {
            section = section.push(
                ui.text(ui.t("browser_new_count"))
                    .size(12)
                    .color(ui.p.muted),
            );
        }
    }
    let link = |label: &str, stage: Stage| {
        ui.button(ui.t(label), Kind::Link)
            .style(styled(ui, Kind::Link, focus == Focus::Inspect(stage)))
            .on_press(M::Inspect(stage))
    };
    let method = ui
        .button(ui.t("browser_method"), Kind::Link)
        .style(styled(ui, Kind::Link, focus == Focus::Method))
        .on_press(M::Route(Route::Methodology));
    let links = if pilot {
        row![
            ui.text(ui.t("browser_pilot_limits"))
                .size(12)
                .color(ui.p.muted)
                .width(Fill),
            method
        ]
        .align_y(Center)
    } else {
        row![
            link("browser_closed_view", Stage::Closed),
            link("browser_remaining_view", Stage::Uninstall),
            method
        ]
    }
    .spacing(10);
    container(section.push(links))
        .width(Fill)
        .padding([12, 0])
        .into()
}

impl State {
    fn side(&self, ui: Ui, id: usize, index: usize) -> View<'static> {
        let r = &self.data().rows[id];
        let label = if index == 0 { "A" } else { "B" };
        let color = if index == 0 { ui.p.blue } else { ui.p.gold };
        let title = row![
            app_mark(ui, 20., r.is_pilot()),
            ui.bold(r.caption()),
            ui.text("⌄").color(ui.p.muted)
        ]
        .spacing(8)
        .align_y(Center);
        let button = ui
            .action(container(title).center_y(Fill), Kind::Secondary)
            .padding([3, 8])
            .style(styled(
                ui,
                Kind::Secondary,
                self.focus == Focus::Side(index),
            ))
            .on_press(M::Side(index));
        let metadata = format!(
            "{}   /   {}   /   n = {}",
            r.series.arch,
            r.series.method_id,
            r.measured()
        );
        let meta = column![button, ui.text(metadata).size(11).color(ui.p.muted)].spacing(3);
        let report = ui
            .button(ui.t("browser_report"), Kind::Link)
            .style(styled(
                ui,
                Kind::Link,
                self.focus == Focus::SideReport(index),
            ))
            .on_press(M::Report(id));
        let mut line = row![tag(ui, label, color), meta, report, space().width(Fill)]
            .align_y(Center)
            .width(Fill)
            .spacing(8);
        let ram = r.median(Metric::Resident);
        let memory = column![
            ui.text(ui.t("browser_idle_ram")).color(ui.p.muted).size(11),
            ui.bold(format::display(Metric::Resident, ram, ui.lang, false))
                .size(15)
        ]
        .align_x(Right);
        line = line.push(memory);
        if let Some(n) = r.mib(Metric::Resident) {
            line = line.push(self.fish(ui, index + 1, n, 74.));
        }
        container(line)
            .width(Fill)
            .center_y(66)
            .padding([0, 6])
            .into()
    }

    fn pair(&self, ui: Ui, a: usize, b: usize) -> View<'static> {
        let swap = ui
            .action(
                container(ui.icon("swap", 16., ui.p.text))
                    .center_x(Fill)
                    .center_y(Fill),
                Kind::Secondary,
            )
            .width(34)
            .height(32)
            .padding(0)
            .style(styled(ui, Kind::Secondary, self.focus == Focus::Swap))
            .on_press(M::Swap);
        let hint = container(ui.text(ui.t("browser_swap")).size(12))
            .padding(6)
            .style(move |_| band(ui));
        let swap = tooltip(swap, hint, tooltip::Position::Bottom);
        row![self.side(ui, a, 0), swap, self.side(ui, b, 1)]
            .align_y(Center)
            .width(Fill)
            .spacing(12)
            .into()
    }

    fn matrix(&self, ui: Ui, cmp: &Comparison, inline: bool) -> View<'static> {
        let data = self.data();
        let keys = if inline {
            data.report_keys()
        } else {
            data.metric_keys()
        };
        let mut table = column![].width(Fill);
        if !cmp.compatible {
            table = table.push(mismatch(ui, cmp)).push(ui.rule());
        }
        table = table.push(line(ui, data, cmp, None, false, self.focus, inline));
        if keys.is_empty() {
            table = table.push(
                container(ui.text(ui.t("studio_compare_no_match")).color(ui.p.muted))
                    .center_x(Fill)
                    .padding([16, 0]),
            );
        }
        let mut previous = None;
        for metric in keys {
            let stage = Stage::of(metric);
            table = table.push(line(
                ui,
                data,
                cmp,
                Some(metric),
                previous != Some(stage),
                self.focus,
                inline,
            ));
            previous = Some(stage);
        }
        table.into()
    }

    fn matrix_footer(&self, ui: Ui, cmp: &Comparison) -> View<'static> {
        let note = if cmp.compatible {
            "browser_row_scale"
        } else {
            "browser_independent"
        };
        let mut line = row![
            ui.text(self.provenance(ui)).size(12).color(ui.p.muted),
            ui.text(ui.t(note)).size(12).color(ui.p.muted),
            space().width(Fill)
        ]
        .spacing(20)
        .align_y(Center);
        // The core keeps the complete local schema. Ten out-of-scope
        // metrics must not trigger a warning for a fully measured pilot.
        let incomplete = if self.is_pilot() {
            PILOT_METRICS
                .iter()
                .any(|k| cmp.metrics.get(k).is_none_or(|r| r.delta.is_none()))
        } else {
            !cmp.complete
        };
        if cmp.compatible && incomplete {
            line = line.push(
                ui.text(ui.t("browser_method_hint"))
                    .size(12)
                    .color(ui.p.coral),
            );
        }
        container(line).width(Fill).center_y(32).into()
    }

    pub(super) fn summary(&self, ui: Ui) -> View<'static> {
        let Some(cmp) = self.data().comparison.as_ref() else {
            return space().into();
        };
        column![self.matrix(ui, cmp, true), self.matrix_footer(ui, cmp)]
            .width(Fill)
            .into()
    }

    pub(super) fn compare_view(&self, ui: Ui) -> View<'_> {
        let data = self.data();
        let ([a, b], Some(cmp)) = (&data.chosen[..], data.comparison.as_ref()) else {
            if data.rows.is_empty() {
                return self.empty(ui, false);
            }
            return self.empty(ui, true);
        };
        let mut page = column![
            controls(ui, data, cmp, self.focus),
            ui.rule(),
            self.pair(ui, *a, *b),
            ui.rule(),
        ];
        if self.is_pilot() {
            let mut note = row![
                ui.icon("pc", 15., ui.p.blue),
                ui.text(ui.t("browser_pilot_conditions"))
                    .size(12)
                    .color(ui.p.muted),
            ]
            .spacing(8)
            .align_y(Center);
            if let Some(ranges) = bloatmark_core::pilot::launch_ranges(cmp, ui.lang) {
                note = note
                    .push(space().width(Fill))
                    .push(ui.bold(ranges).size(12));
            }
            page = page.push(container(note).padding([7, 8])).push(ui.rule());
        }
        let page = page
            .push(self.matrix(ui, cmp, false))
            .push(self.matrix_footer(ui, cmp))
            .push(ui.rule())
            .push(insights(ui, cmp, self.focus, self.is_pilot()))
            .width(Fill);
        scroll(ui, page).id(SCROLL).height(Fill).into()
    }
}
