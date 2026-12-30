//! One labeled complete trial, never a reconstructed trace of the median.
use super::{Focus, Message as M, View, controls::styled, format, model::Record};
use crate::ui::{Kind, Ui};
use bloatmark_core::{Metric, Point};
use iced::{
    Center, Fill, Right,
    widget::{column, container, row, space, svg},
};
use std::fmt::Write as _;

const SAMPLES_PER_PAGE: usize = 12;
fn value(metric: Metric, p: &Point) -> u64 {
    match metric {
        Metric::Resident | Metric::ClosedResident => p.private_ws_bytes,
        Metric::Commit | Metric::ClosedCommit => p.private_commit_bytes,
        Metric::Cpu | Metric::ClosedCpu => p.cpu_bp,
        _ => unreachable!("only counters with a public time series"),
    }
}

fn seconds(ms: u64, ui: Ui) -> String {
    format!(
        "{} {}",
        format::number(ms as f64 / 1000., ui.lang, false),
        ui.t("browser_sec")
    )
}

fn line(points: &[Point], metric: Metric, peak: u64) -> String {
    let last = points.last().map_or(1, |p| p.elapsed_ms).max(1) as f64;
    let mut previous = None;
    let mut path = String::new();
    for p in points {
        let x = 600. * p.elapsed_ms as f64 / last;
        let y = 132. - 120. * value(metric, p) as f64 / peak.max(1) as f64;
        let command = match previous {
            Some(t) if matches!(p.elapsed_ms.checked_sub(t), Some(500..=1500)) => 'L',
            _ => 'M',
        };
        write!(path, "{command}{x:.2} {y:.2}").unwrap();
        previous = Some(p.elapsed_ms);
    }
    path
}

pub(super) fn trace(
    ui: Ui,
    record: &Record,
    metric: Metric,
    table: bool,
    page: usize,
    focus: Focus,
) -> View<'static> {
    let Some((trial, points)) = record.trace(metric) else {
        let synthetic = record.series.kind == bloatmark_core::Kind::Synthetic;
        let values: Vec<_> = record
            .series
            .trials
            .iter()
            .enumerate()
            .filter_map(|(i, trial)| {
                let value = trial.metrics.get(&metric).copied().flatten()?;
                (trial.status == bloatmark_core::Status::Complete && !trial.quality_issue)
                    .then_some((i + 1, value))
            })
            .collect();
        let explanation = ui.t(if record.is_pilot() {
            "browser_pilot_chart"
        } else if synthetic {
            "browser_demo_null"
        } else {
            "browser_lab_null"
        });
        let mut group = column![ui.rule(), space().height(2)].spacing(7);
        // Individual values have no common time axis. Each bar starts at
        // zero and is labeled with the actual public trial ordinal.
        if (1..=5).contains(&values.len()) {
            let scale = values.iter().map(|(_, n)| *n as f64).collect();
            group = group.push(ui.bold(ui.t("browser_per_trial")).size(14));
            for (id, value) in values {
                let measure = format::display(metric, Some(value as f64), ui.lang, false);
                let meter = super::controls::meter(ui, scale, value as f64, false);
                let value = ui.mono(measure).size(12).width(96).align_x(Right);
                group = group.push(
                    row![
                        ui.mono(format!("#{id:02}")).size(13).color(ui.p.muted),
                        meter,
                        value
                    ]
                    .align_y(Center)
                    .spacing(10),
                );
            }
        } else if values.is_empty() {
            group = group.push(ui.bold(ui.t("browser_no_samples")).size(15));
        }
        if matches!(
            metric,
            Metric::Resident
                | Metric::Commit
                | Metric::Cpu
                | Metric::ClosedResident
                | Metric::ClosedCommit
                | Metric::ClosedCpu
        ) {
            group = group.push(ui.text(explanation).size(12).color(ui.p.muted));
        }
        return group.into();
    };
    let peak = points
        .iter()
        .map(|p| value(metric, p))
        .max()
        .unwrap_or_default();
    let time = points.last().map_or(0, |p| p.elapsed_ms);
    let [r, g, b, _] = ui.p.blue.into_rgba8();
    let [x, y, z, _] = ui.p.line.into_rgba8();
    let path = line(points, metric, peak);
    let chart = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 600 140" preserveAspectRatio="none">
       <path fill="none" stroke-dasharray="3 5" stroke="#{x:02x}{y:02x}{z:02x}" d="M0 12H600M0 42H600M0 72H600M0 102H600M0 132H600"/>
       <path fill="none" stroke="#{r:02x}{g:02x}{b:02x}" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" d="{path}"/>
       </svg>"##
    );
    let title = format!(
        "{} {trial}   /   {} {}",
        ui.t("browser_run"),
        ui.t("report_peak"),
        format::display(metric, Some(peak as f64), ui.lang, false)
    );
    let graph = svg(svg::Handle::from_memory(chart.into_bytes()))
        .width(Fill)
        .height(135)
        .content_fit(iced::ContentFit::Fill);
    let mut plot = column![
        ui.bold(title).size(14),
        graph,
        row![
            ui.mono(seconds(0, ui)),
            space().width(Fill),
            ui.mono(seconds(time, ui))
        ],
        ui.button(
            ui.t(if table {
                "browser_hide"
            } else {
                "browser_show_samples"
            }),
            Kind::Link
        )
        .style(styled(ui, Kind::Link, focus == Focus::Table))
        .on_press(M::ToggleTrace)
    ]
    .spacing(5)
    .width(Fill);
    if table {
        let pages = points.len().div_ceil(SAMPLES_PER_PAGE);
        let page = page.min(pages.saturating_sub(1));
        let nav = row![
            ui.button(ui.t("browser_previous"), Kind::Ghost)
                .style(styled(ui, Kind::Ghost, focus == Focus::Prev))
                .on_press_maybe(page.checked_sub(1).map(M::TracePage)),
            ui.mono(format!("{} / {}", page + 1, pages)),
            ui.button(ui.t("browser_next"), Kind::Ghost)
                .style(styled(ui, Kind::Ghost, focus == Focus::Next))
                .on_press_maybe((page + 1 < pages).then_some(M::TracePage(page + 1))),
        ]
        .spacing(8)
        .align_y(Center);
        plot = plot
            .push(container(nav).center_x(Fill))
            .push(row![
                ui.text(ui.t("browser_elapsed")).size(12),
                ui.text(format::unit(metric, ui.lang))
                    .size(12)
                    .align_x(Right)
                    .width(Fill)
            ])
            .push(ui.rule());
        for p in points
            .iter()
            .skip(page * SAMPLES_PER_PAGE)
            .take(SAMPLES_PER_PAGE)
        {
            plot = plot.push(row![
                ui.mono(seconds(p.elapsed_ms, ui)),
                space().width(Fill),
                ui.mono(value(metric, p).to_string())
            ]);
        }
    }
    plot.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_trace_does_not_bridge_missing_intervals_or_hide_zero() {
        let points = [1000, 2000, 4500, 5500].map(|elapsed_ms| Point {
            elapsed_ms,
            cpu_bp: 0,
            private_ws_bytes: 50,
            private_commit_bytes: 200,
        });
        let cpu = line(&points, Metric::Cpu, 0);
        assert_eq!(cpu.matches('M').count(), 2);
        assert_eq!(cpu.matches("132.00").count(), 4);
        let ws = line(&points, Metric::ClosedResident, 100);
        assert_eq!(ws.matches("72.00").count(), 4);
        assert_eq!(value(Metric::Commit, &points[0]), 200);
    }
}
