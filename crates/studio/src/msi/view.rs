//! Contents on the left, a list in the middle, one item on the right.
use super::{
    DETAILS, Found, Message as M, OVERVIEW, Place, ROW, ROWS, SEARCH, Shown, State, exam,
    jobs::Notice,
};
use crate::{
    editor::labels::shorten,
    ui::{Kind, Tone, Ui},
    widgets::{caps, check, compact, field, icon_button, meta, path, rows, scroll, separator, tag},
};
use bloatmark_packaging::view::{
    Contents, Counts, Item, ReadError, STORAGES, SectionId, Value, changes,
};
use bloatmark_report::labels::{self, grouped};
use iced::{
    Alignment, Color, Element, Fill,
    widget::{Column, column, container, row, space, text},
};

type El<'a> = Element<'a, M>;

/// Widths of the columns with the state and the action.
const STATE: f32 = 98.;
const KIND: f32 = 150.;
/// A narrower list leaves the action to the details panel.
const WIDE: f32 = 560.;
/// Average width of a character in the list.
const GLYPH: f32 = 7.6;

fn tint(ui: Ui, state: Found) -> Color {
    match state {
        Found::Added => ui.p.sea,
        Found::Removed => ui.p.coral,
        Found::Changed => ui.p.gold,
        Found::Same => ui.p.muted,
    }
}

/// Properties have a value, and everything else has an action.
fn second_column(ui: Ui, item: &Item) -> String {
    let value = || {
        let mut facts = item.facts.iter();
        let fact = facts.find(|fact| fact.label.code() == "value")?;
        Some(labels::value(ui.lang, &fact.value))
    };
    match item.kind {
        "row" => String::new(),
        "property" => value().unwrap_or_default(),
        _ => labels::kind(ui.lang, item).into(),
    }
}

pub(super) fn panel<'a>(ui: Ui, content: impl Into<El<'a>>) -> El<'a> {
    container(content)
        .style(move |_| ui.style(Tone::Panel))
        .padding([12, 14])
        .width(Fill)
        .into()
}

/// A name and a value that can be long.
pub(super) fn named<'a>(ui: Ui, name: impl Into<String>, value: impl Into<String>) -> El<'a> {
    row![
        meta(ui, name).width(190),
        ui.mono(value)
            .size(12)
            .width(Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
    ]
    .spacing(12)
    .into()
}

impl State {
    pub(crate) fn view(&self, ui: Ui) -> El<'_> {
        // The banner always has a place. Otherwise the list below would become
        // a new widget and lose its position.
        let banner: El<'_> = match &self.notice {
            Some(notice) => container(self.banner(ui, notice))
                .padding(iced::padding::top(10))
                .into(),
            None => space().into(),
        };
        let page = column![column![self.bar(ui), banner], ui.rule()]
            .spacing(10)
            .padding(iced::padding::vertical(12))
            .width(Fill)
            .height(Fill);
        if let Some(screen) = &self.screen {
            return page.push(self.exam_page(ui, screen)).into();
        }
        let Some(shown) = &self.shown else {
            return page.push(empty(ui)).into();
        };
        let sidebar = (ui.width * 0.17).clamp(216., 240.).floor();
        let mut area = row![
            container(self.sidebar(ui, shown))
                .width(sidebar)
                .height(Fill),
            separator(ui)
        ]
        .spacing(14)
        .height(Fill);
        area = match &self.place {
            Place::Overview => area.push(overview(ui, shown)),
            place => {
                let details = (ui.width * 0.31).clamp(320., 480.).floor();
                let width = ui.width - sidebar - details - 60.;
                area.push(self.listing(ui, shown, place, width))
                    .push(separator(ui))
                    .push(container(self.details(ui)).width(details).height(Fill))
            }
        };
        page.push(area).into()
    }

    fn bar(&self, ui: Ui) -> El<'_> {
        let idle = self.running.is_none();
        let on = |message: M| idle.then_some(message);
        let mut bar = row![].spacing(8).align_y(Alignment::Center);
        if let Some(screen) = &self.screen {
            return self.exam_bar(ui, screen);
        }
        let Some(shown) = &self.shown else {
            bar = bar.push(ui.heading(ui.t("msi_report_show")));
            if let Some(running) = &self.running {
                bar = bar
                    .push(space().width(Fill))
                    .push(meta(ui, ui.t(running.title())));
            }
            return bar.into();
        };
        let limit = ((ui.width - 780.) / 9. / if self.compared() { 2. } else { 1. }) as usize;
        let name = |contents: &Contents| {
            let name = labels::safe(ui.lang, &contents.package.name);
            ui.bold(shorten(&name, limit.max(12))).size(15)
        };
        bar = bar.push(name(&shown.before));
        if let Some(newer) = shown.newer() {
            bar = bar.push(ui.text("→").color(ui.p.muted)).push(name(newer));
        }
        bar = bar.push(space().width(Fill));
        if let Some(running) = &self.running {
            bar = bar.push(meta(ui, ui.t(running.title())));
        }
        bar = bar.push(compact(
            ui,
            ui.t("msi_open_other"),
            Kind::Ghost,
            on(M::Open),
        ));
        if self.compared() {
            bar = bar.push(compact(ui, ui.t("msi_swap"), Kind::Ghost, on(M::Swap)));
        }
        let save = if self.compared() {
            Kind::Primary
        } else {
            Kind::Secondary
        };
        let compare = if self.compared() {
            Kind::Secondary
        } else {
            Kind::Primary
        };
        bar.push(compact(
            ui,
            ui.t("exam_start"),
            Kind::Ghost,
            on(M::Exam(exam::Message::Start)),
        ))
        .push(compact(
            ui,
            ui.t("msi_compare_with"),
            compare,
            on(M::Compare),
        ))
        .push(compact(ui, ui.t("msi_save_report"), save, on(M::Save)))
        .into()
    }

    fn banner(&self, ui: Ui, notice: &Notice) -> El<'_> {
        let (title, body, detail) = match notice {
            Notice::Unread { name, error } => {
                let name = labels::safe(ui.lang, name);
                let detail = match error {
                    ReadError::Io(e) => e.to_string(),
                    ReadError::Damaged(e) | ReadError::Unsupported(e) => e.clone(),
                    _ => String::new(),
                };
                (
                    ui.lang.render("msi_error_file", &[("name", &name)]),
                    labels::error(ui.lang, error),
                    detail,
                )
            }
            Notice::Saved(path) => {
                let path = path.to_string_lossy().into_owned();
                (ui.t("msi_report_saved").into(), "", path)
            }
            Notice::Exists => {
                let text = ui.t("msi_report_exists");
                (ui.t("msi_report_failed").into(), text, String::new())
            }
            Notice::TwoFiles => (ui.t("msi_two_files").into(), "", String::new()),
            Notice::Unsaved(e) => (ui.t("msi_report_failed").into(), "", e.clone()),
            Notice::Unprepared(e) => (ui.t("exam_prepare_failed").into(), "", e.clone()),
            Notice::NoResult(e) => (ui.t("exam_unread").into(), "", e.clone()),
            Notice::Crashed(e) => (ui.t("msi_error_crash").into(), "", e.clone()),
        };
        let good = matches!(notice, Notice::Saved(_));
        let color = if good { ui.p.sea } else { ui.p.coral };
        let mut text = column![ui.bold(title).size(14).color(color)]
            .spacing(3)
            .width(Fill);
        if !body.is_empty() {
            text = text.push(ui.text(body).size(13));
        }
        if !detail.is_empty() {
            text = text.push(path(ui, labels::safe(ui.lang, &detail)));
        }
        let close = ui
            .action(ui.icon("close", 14., ui.p.muted), Kind::Ghost)
            .on_press(M::Dismiss);
        panel(ui, row![text, close].spacing(10))
    }

    fn sidebar(&self, ui: Ui, shown: &Shown) -> El<'_> {
        let entry = |title: String, count: Option<usize>, place: Place| -> El<'_> {
            let kind = if self.place == place {
                Kind::Selected
            } else {
                Kind::Ghost
            };
            let count = count.map(grouped).unwrap_or_default();
            let line = row![
                container(ui.text(title).size(13).wrapping(text::Wrapping::None))
                    .width(Fill)
                    .clip(true),
                ui.mono(count).size(12).color(ui.p.muted)
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            ui.action(container(line).center_y(Fill), kind)
                .width(Fill)
                .padding([2, 8])
                .on_press(M::Go(place))
                .into()
        };
        let mut list = column![entry(ui.t("msi_overview").into(), None, Place::Overview)]
            .spacing(1)
            .width(Fill);
        for id in SectionId::ALL {
            let count = match shown.comparison() {
                Some(comparison) => Counts::of(comparison.section(id)).differences(),
                None => shown.before.section(id).len(),
            };
            let title = labels::section(ui.lang, id).into();
            list = list.push(entry(title, Some(count), Place::Section(id)));
        }
        list = list.push(
            container(caps(ui, ui.t("msi_tables")))
                .padding(iced::padding::top(12).left(8).bottom(4)),
        );
        for (name, count) in tables(shown) {
            let title = shorten(&labels::safe(ui.lang, &name), 26);
            list = list.push(entry(
                title,
                Some(count),
                Place::Table(name.as_str().into()),
            ));
        }
        scroll(ui, list).height(Fill).into()
    }

    fn listing(&self, ui: Ui, shown: &Shown, place: &Place, width: f32) -> El<'_> {
        let title = match place {
            Place::Section(id) => labels::section(ui.lang, *id).to_owned(),
            Place::Table(name) => labels::safe(ui.lang, name),
            Place::Overview => String::new(),
        };
        let total = grouped(self.list.passed.len());
        let mut head = row![ui.heading(title), ui.mono(total).size(13).color(ui.p.muted)]
            .spacing(10)
            .align_y(Alignment::Center);
        head = head.push(space().width(Fill));
        if shown.after.is_some() {
            head = head.push(check(
                ui,
                ui.t("msi_only_differences"),
                self.only_differences,
                M::OnlyDifferences(!self.only_differences),
            ));
        }
        let search = field(ui, ui.t("msi_search"), &self.query, M::Query).id(SEARCH);
        let mut list = column![head, search].spacing(8).width(Fill).height(Fill);
        if matches!(place, Place::Table(name) if **name == *STORAGES) {
            list = list.push(meta(ui, ui.t("msi_storages_note")));
        }
        list = list.push(ui.rule());
        if self.list.passed.is_empty() {
            let text = if !self.query.is_empty() {
                "msi_nothing_found"
            } else if self.list.pairs.is_empty() {
                "msi_nothing_here"
            } else {
                "msi_no_differences"
            };
            return list.push(meta(ui, ui.t(text))).into();
        }
        let table = rows(ui, self.window, ROW, self.list.passed.len(), |n| {
            self.line(ui, self.list.passed[n], width)
        });
        list.push(
            table
                .id(ROWS)
                .on_scroll(|v| M::Scroll(v.absolute_offset().y, v.bounds().height)),
        )
        .into()
    }

    fn line(&self, ui: Ui, at: usize, width: f32) -> El<'_> {
        let Some((state, before, after)) = self.pair(at) else {
            return space().into();
        };
        let Some(item) = after.or(before) else {
            return space().into();
        };
        let mut second = second_column(ui, item);
        if width < WIDE && item.kind != "property" {
            second.clear();
        }
        let wide = if item.kind == "property" {
            width * 0.45
        } else {
            KIND
        };
        let mut free = width - 40.;
        let mut line = row![].spacing(10).align_y(Alignment::Center);
        if !second.is_empty() {
            free -= wide + 10.;
        }
        if self.compared() {
            free -= STATE + 10.;
        }
        let title = ending(
            &labels::title(ui.lang, item),
            (free / GLYPH).max(12.) as usize,
        );
        line = line.push(
            container(ui.mono(title).size(12).wrapping(text::Wrapping::None))
                .width(Fill)
                .clip(true),
        );
        if !second.is_empty() {
            let second = shorten(&second, (wide / 6.6) as usize);
            line = line.push(meta(ui, second).width(wide).wrapping(text::Wrapping::None));
        }
        if self.compared() {
            let name = labels::state(ui.lang, state);
            line = line.push(ui.text(name).size(12).color(tint(ui, state)).width(STATE));
        }
        let kind = if self.selected == Some(at) {
            Kind::Selected
        } else {
            Kind::Ghost
        };
        let button = ui
            .action(container(line).width(Fill).center_y(Fill), kind)
            .width(Fill)
            .padding([3, 8])
            .height(ROW - 1.)
            .on_press(M::Select(at));
        column![button, ui.rule()].into()
    }

    fn details(&self, ui: Ui) -> El<'_> {
        let Some((state, before, after)) = self.selected.and_then(|at| self.pair(at)) else {
            return meta(ui, ui.t("msi_select_hint")).into();
        };
        let Some(item) = after.or(before) else {
            return meta(ui, ui.t("msi_select_hint")).into();
        };
        let title = labels::title(ui.lang, item);
        let mut body = column![path_like(ui, &title)].spacing(9).width(Fill);
        let mut under = row![].spacing(8).align_y(Alignment::Center);
        if self.compared() {
            under = under.push(tag(ui, labels::state(ui.lang, state), tint(ui, state)));
        }
        if item.kind != "row" {
            under = under.push(meta(ui, labels::kind(ui.lang, item)));
        }
        let mut copied = title;
        let mut shown = vec![];
        if let (Found::Changed, Some(old), Some(new)) = (state, before, after) {
            body = body.push(under);
            for change in changes(old, new) {
                let label = labels::label(ui.lang, &change.label);
                let (old, new) = labels::sides(ui.lang, &change);
                let (old, new) = (old.unwrap_or("—".into()), new.unwrap_or("—".into()));
                copied.push_str(&format!("\n{label}: {old} → {new}"));
                body = body.push(changed(ui, label, old, new));
                shown.push(change.label);
            }
            body = body.push(ui.rule()).push(caps(ui, ui.t("msi_other_facts")));
        } else {
            body = body.push(under);
        }
        for fact in item
            .facts
            .iter()
            .filter(|fact| !shown.contains(&fact.label))
        {
            let label = labels::label(ui.lang, &fact.label);
            let value = labels::value(ui.lang, &fact.value);
            copied.push_str(&format!("\n{label}: {value}"));
            let value = if value.is_empty() {
                ui.t("msi_value_empty").into()
            } else {
                value
            };
            body = body.push(column![meta(ui, label), path_like(ui, &value)].spacing(2));
        }
        if item.kind != "row" {
            body = body.push(ui.rule()).push(
                meta(ui, labels::source(ui.lang, item)).wrapping(text::Wrapping::WordOrGlyph),
            );
        }
        let copy = icon_button(
            ui,
            "notes",
            ui.t("msi_copy"),
            Kind::Secondary,
            Some(M::Copy(copied)),
        );
        scroll(ui, body.push(copy)).id(DETAILS).height(Fill).into()
    }
}

/// The end of a path tells more than its beginning. Other names keep both.
pub(super) fn ending(title: &str, limit: usize) -> String {
    let count = title.chars().count();
    if count <= limit || !title.contains('\\') {
        return shorten(title, limit);
    }
    let rest: String = title.chars().skip(count + 1 - limit).collect();
    format!("…{rest}")
}

/// Paths, keys and identifiers can break at any character.
fn path_like<'a>(ui: Ui, value: &str) -> text::Text<'a, iced::Theme, iced::Renderer> {
    ui.mono(value)
        .size(12)
        .wrapping(text::Wrapping::WordOrGlyph)
}

fn changed<'a>(ui: Ui, label: String, old: String, new: String) -> El<'a> {
    column![
        meta(ui, label),
        path_like(ui, &old).color(ui.p.coral),
        row![
            ui.mono("→").size(12).color(ui.p.muted),
            path_like(ui, &new).color(ui.p.sea).width(Fill)
        ]
        .spacing(6),
    ]
    .spacing(2)
    .into()
}

/// Every table, or only those with differences.
fn tables(shown: &Shown) -> Vec<(String, usize)> {
    let Some(comparison) = shown.comparison() else {
        return shown.before.tables();
    };
    let found = comparison.tables.iter();
    found
        .map(|table| (table.name.clone(), Counts::of(&table.pairs).differences()))
        .filter(|(_, differences)| *differences > 0)
        .collect()
}

fn empty<'a>(ui: Ui) -> El<'a> {
    let body = column![
        ui.title(ui.t("msi_empty_title")),
        ui.text(ui.t("msi_empty_text")),
        meta(ui, ui.t("msi_empty_safe")).size(13),
        container(
            row![
                icon_button(ui, "file", ui.t("msi_open"), Kind::Primary, Some(M::Open)),
                icon_button(
                    ui,
                    "pc",
                    ui.t("exam_open_result"),
                    Kind::Secondary,
                    Some(M::Exam(exam::Message::Open))
                )
            ]
            .spacing(8)
        )
        .padding(iced::padding::vertical(6)),
        meta(ui, ui.t("msi_drop_hint")).size(13),
    ]
    .spacing(10)
    .max_width(680);
    container(body)
        .padding(iced::padding::vertical(26))
        .width(Fill)
        .height(Fill)
        .into()
}

fn overview<'a>(ui: Ui, shown: &Shown) -> El<'a> {
    let mut body = column![].spacing(14).width(Fill);
    if let Some(verdict) = verdict(ui, shown) {
        body = body.push(verdict).push(summary(ui, shown));
    }
    body = body.push(identity(
        ui,
        "msi_before",
        &shown.before,
        shown.after.is_some(),
    ));
    if let Some(newer) = shown.newer() {
        body = body.push(identity(ui, "msi_after", newer, true));
    } else {
        let mut product =
            column![caps(ui, labels::section(ui.lang, SectionId::Product))].spacing(6);
        for item in shown.before.section(SectionId::Product) {
            let value = second_column(ui, item);
            product = product.push(named(ui, labels::title(ui.lang, item), value));
        }
        body = body.push(panel(ui, product));
    }
    let other = shown.newer().unwrap_or(&shown.before).other_changes();
    if !other.is_empty() {
        let mut list = column![caps(ui, ui.t("msi_other_changes"))].spacing(3);
        for (name, count) in other {
            let title = format!("{name} · {}", grouped(count));
            list = list.push(compact(
                ui,
                title,
                Kind::Link,
                Some(M::Go(Place::Table(name.into()))),
            ));
        }
        body = body.push(panel(ui, list));
    }
    body = body.push(meta(ui, ui.t("msi_hidden_note")));
    let page = scroll(ui, body).id(OVERVIEW);
    page.width(Fill).height(Fill).into()
}

fn identity<'a>(ui: Ui, title: &str, contents: &Contents, titled: bool) -> El<'a> {
    let package = &contents.package;
    let title = ui.t(if titled { title } else { "msi_file" });
    let size = labels::value(ui.lang, &Value::Bytes(package.bytes));
    let signed = if package.signed {
        "msi_signature_present"
    } else {
        "msi_signature_absent"
    };
    let body = column![
        caps(ui, title),
        named(ui, ui.t("msi_file"), labels::safe(ui.lang, &package.name)),
        named(ui, ui.t("msi_fact_size"), size),
        named(ui, ui.t("msi_fact_sha256"), package.sha256.clone()),
        named(ui, ui.t("msi_signature"), ui.t(signed)),
    ];
    panel(ui, body.spacing(6))
}

fn verdict<'a>(ui: Ui, shown: &Shown) -> Option<El<'a>> {
    let comparison = shown.comparison()?;
    let relation = &comparison.relation;
    let (title, text) = labels::outcome(ui.lang, relation.outcome);
    let mut body = column![ui.heading(title), ui.text(text)].spacing(8);
    for note in &relation.notes {
        let note = labels::note(ui.lang, *note, relation);
        body = body.push(ui.text(format!("•  {note}")).size(13));
    }
    if comparison.unverified_files > 0 {
        let count = grouped(comparison.unverified_files);
        let note = ui.lang.render("msi_unverified", &[("count", &count)]);
        body = body.push(ui.text(format!("•  {note}")).size(13));
    }
    Some(panel(ui, body.push(meta(ui, ui.t("msi_based_on_tables")))))
}

fn summary<'a>(ui: Ui, shown: &Shown) -> El<'a> {
    let cell = |value: String, color: Color| ui.mono(value).size(12).width(110).color(color);
    let mut head = row![caps(ui, ui.t("msi_section")).width(Fill)].spacing(8);
    for state in Found::ALL {
        head = head.push(meta(ui, labels::state(ui.lang, state)).width(110));
    }
    let mut body: Column<'a, M> = column![container(head).padding([0, 8])].spacing(2);
    for id in SectionId::ALL {
        let found = shown
            .comparison()
            .map(|comparison| Counts::of(comparison.section(id)));
        let found = found.unwrap_or_default();
        let counts = [found.added, found.removed, found.changed, found.same];
        let mut line = row![ui.text(labels::section(ui.lang, id)).size(13).width(Fill)]
            .spacing(8)
            .align_y(Alignment::Center);
        for (state, count) in Found::ALL.into_iter().zip(counts) {
            let color = if count > 0 {
                tint(ui, state)
            } else {
                ui.p.muted
            };
            line = line.push(cell(grouped(count), color));
        }
        let line = ui
            .action(container(line).center_y(Fill), Kind::Ghost)
            .width(Fill)
            .padding([2, 8])
            .on_press(M::Go(Place::Section(id)));
        body = body.push(line);
    }
    panel(ui, body)
}
