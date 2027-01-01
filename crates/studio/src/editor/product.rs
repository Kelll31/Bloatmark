//! Product data and Start menu shortcuts of a folder project. Every keystroke
//! is checked by the packaging layer. Mistakes only block the build.
use super::widgets::{caps, compact, field, meta, path, scroll, separator, tag};
use super::{El, Message as M, Page, Pick, State, labels};
use crate::browser::controls::picker;
use crate::ui::{Kind, Ui};
use bloatmark_packaging::{Blocker, MAX_FIELD, MAX_SHORTCUTS, Product, Shortcut};
use iced::widget::{Column, column, container, row, space};
use iced::{Alignment, Fill};

/// Text fields of the import dialog and of the product page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Publisher,
    Website,
    Support,
    AppId,
    Version,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Name,
    Target,
    Arguments,
}

pub(super) fn is_product(blocker: &Blocker) -> bool {
    blocker.code.starts_with("product_") || blocker.code.starts_with("shortcut_")
}

/// A pasted text never exceeds what a plan can hold.
fn bounded(mut value: String) -> String {
    value.truncate(value.floor_char_boundary(MAX_FIELD));
    value
}

pub(super) fn labeled<'a>(ui: Ui, label: &str, input: impl Into<El<'a>>) -> El<'a> {
    column![caps(ui, label), input.into()]
        .spacing(5)
        .width(Fill)
        .into()
}

impl State {
    pub(super) fn edit(&mut self, field: Field, value: String) {
        self.project.edit_product(|product, _| {
            let target = match field {
                Field::Name => &mut product.name,
                Field::Publisher => &mut product.publisher,
                Field::Website => &mut product.website,
                Field::Support => &mut product.support,
                Field::AppId | Field::Version => return,
            };
            *target = bounded(value);
        });
        self.invalidate();
    }

    pub(super) fn edit_shortcut(&mut self, index: usize, part: Part, value: String) {
        self.project.edit_product(|_, shortcuts| {
            if let Some(item) = shortcuts.get_mut(index) {
                *match part {
                    Part::Name => &mut item.name,
                    Part::Target => &mut item.target,
                    Part::Arguments => &mut item.arguments,
                } = bounded(value);
            }
        });
        self.invalidate();
    }

    pub(super) fn add_shortcut(&mut self) {
        let plan = &self.project.plan;
        if plan.shortcuts.len() >= MAX_SHORTCUTS {
            return;
        }
        // Offer the first program that has no shortcut yet.
        let programs = plan.programs();
        let target = programs
            .iter()
            .find(|path| !plan.shortcuts.iter().any(|s| s.target == **path))
            .or(programs.first())
            .map(|path| (*path).to_owned());
        let Some(target) = target else {
            return;
        };
        let file = labels::filename(&target);
        let name = file.rsplit_once('.').map_or(file, |(stem, _)| stem).into();
        self.project.edit_product(|_, shortcuts| {
            shortcuts.push(Shortcut {
                name,
                target,
                arguments: String::new(),
            });
        });
        self.invalidate();
    }

    pub(super) fn remove_shortcut(&mut self, index: usize) {
        self.project.edit_product(|_, shortcuts| {
            if index < shortcuts.len() {
                shortcuts.remove(index);
            }
        });
        self.invalidate();
    }

    pub(super) fn set_icon(&mut self, digest: Option<String>) {
        self.project
            .edit_product(|product, _| product.icon = digest);
        self.invalidate();
    }

    pub(super) fn product_page(&self, ui: Ui) -> El<'_> {
        let heading = self.page_title(ui, ui.t("editor_product"));
        let Some(product) = &self.project.plan.product else {
            let hint = column![
                ui.text(ui.t("editor_product_missing")).width(Fill),
                compact(
                    ui,
                    ui.t("editor_from_folder"),
                    Kind::Primary,
                    Some(M::Portable)
                )
            ]
            .spacing(12);
            return page(heading, hint.into());
        };
        let work = row![
            scroll(ui, self.product_fields(ui, product))
                .width(Fill)
                .height(Fill),
            separator(ui),
            scroll(ui, self.shortcut_list(ui)).width(Fill).height(Fill),
        ]
        .spacing(14)
        .height(Fill);
        page(heading, work.into())
    }

    fn product_fields<'a>(&'a self, ui: Ui, product: &'a Product) -> Column<'a, M> {
        let entry = |label, hint, value: &'a str, target| {
            let input = field(ui, hint, value, move |v| M::Edit(target, v));
            labeled(ui, ui.t(label), input)
        };
        let example = ui.t("editor_publisher_example");
        let data = column![
            entry("editor_product_name", "", &product.name, Field::Name),
            entry(
                "editor_publisher",
                example,
                &product.publisher,
                Field::Publisher
            ),
            entry(
                "editor_website",
                "https://",
                &product.website,
                Field::Website
            ),
            entry(
                "editor_support",
                "https://",
                &product.support,
                Field::Support
            ),
            self.icon_row(ui, product.icon.as_deref()),
            meta(ui, ui.t("editor_product_hint")),
        ]
        .spacing(14)
        .width(Fill);
        let blockers = &self.project.lint.blockers;
        let problems: Vec<_> = blockers.iter().filter(|b| is_product(b)).collect();
        if problems.is_empty() {
            data.push(ui.text(ui.t("editor_product_ready")).color(ui.p.sea))
        } else {
            data.push(problem_list(ui, &problems))
        }
    }

    fn icon_row(&self, ui: Ui, digest: Option<&str>) -> El<'_> {
        let mut line = row![
            caps(ui, ui.t("editor_icon")),
            space().width(Fill),
            compact(
                ui,
                ui.t("editor_choose_icon"),
                Kind::Secondary,
                Some(M::Pick(Pick::Icon))
            )
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if digest.is_some() {
            line = line.push(compact(
                ui,
                ui.t("editor_remove"),
                Kind::Ghost,
                Some(M::ClearIcon),
            ));
        }
        let state = match digest {
            Some(digest) => path(ui, format!("SHA-256  {digest}")),
            None => meta(ui, ui.t("editor_no_icon")).into(),
        };
        column![line, state].spacing(5).into()
    }

    fn shortcut_list(&self, ui: Ui) -> Column<'_, M> {
        let plan = &self.project.plan;
        let programs = plan.programs();
        let mut list = column![
            row![
                ui.heading(ui.t("editor_shortcuts")),
                space().width(Fill),
                compact(
                    ui,
                    ui.t("editor_add_shortcut"),
                    Kind::Secondary,
                    (!programs.is_empty() && plan.shortcuts.len() < MAX_SHORTCUTS)
                        .then_some(M::AddShortcut)
                )
            ]
            .align_y(Alignment::Center)
        ]
        .spacing(12)
        .width(Fill);
        if plan.shortcuts.is_empty() {
            list = list.push(meta(
                ui,
                ui.t(if programs.is_empty() {
                    "editor_no_programs"
                } else {
                    "editor_no_shortcuts"
                }),
            ));
        }
        plan.shortcuts
            .iter()
            .enumerate()
            .fold(list, |list, (i, item)| {
                list.push(ui.rule())
                    .push(shortcut_form(ui, &programs, i, item))
            })
    }

    /// Product summary on the build page, or advice for an older plan.
    pub(super) fn product_card(&self, ui: Ui) -> El<'static> {
        let plan = &self.project.plan;
        let Some(product) = &plan.product else {
            return meta(ui, ui.t("editor_product_missing")).into();
        };
        let ready = !self.project.lint.blockers.iter().any(is_product);
        row![
            column![
                ui.bold(labels::shorten(&product.name, 44)),
                meta(ui, labels::shorten(&product.publisher, 60)),
            ]
            .spacing(3)
            .width(Fill),
            tag(
                ui,
                format!("{}  {}", ui.t("editor_shortcuts"), plan.shortcuts.len()),
                ui.p.muted
            ),
            compact(
                ui,
                ui.t("editor_product"),
                if ready {
                    Kind::Secondary
                } else {
                    Kind::Primary
                },
                Some(M::Page(Page::Product))
            )
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    }
}

fn shortcut_form<'a>(ui: Ui, programs: &[&str], index: usize, item: &'a Shortcut) -> Column<'a, M> {
    let input = |label, value: &'a str, part| {
        let input = field(ui, "", value, move |v| M::Shortcut(index, part, v));
        labeled(ui, ui.t(label), input)
    };
    // A program that left the package stays visible until it is replaced.
    let missing = (!programs.contains(&item.target.as_str())).then_some(item.target.as_str());
    let options = missing
        .into_iter()
        .chain(programs.iter().copied())
        .map(|path| (path.to_owned(), labels::shorten(path, 52)))
        .collect();
    let program = picker(
        ui,
        options,
        item.target.clone(),
        move |target| M::Shortcut(index, Part::Target, target),
        Fill,
        false,
    );
    let remove = compact(
        ui,
        ui.t("editor_remove"),
        Kind::Ghost,
        Some(M::RemoveShortcut(index)),
    );
    column![
        row![
            input("editor_shortcut_name", &item.name, Part::Name),
            remove
        ]
        .spacing(8)
        .align_y(Alignment::End),
        labeled(ui, ui.t("editor_program"), program),
        input("editor_arguments", &item.arguments, Part::Arguments),
    ]
    .spacing(8)
}

fn problem_list<'a>(ui: Ui, problems: &[&'a Blocker]) -> Column<'a, M> {
    problems.iter().fold(Column::new().spacing(5), |list, b| {
        let text = labels::shared(ui.lang, "blocker", &b.code, &b.message);
        list.push(ui.text(text).size(13).color(ui.p.gold))
    })
}

fn page<'a>(heading: El<'a>, body: El<'a>) -> El<'a> {
    column![heading, container(body).height(Fill)]
        .spacing(12)
        .padding(iced::padding::vertical(12))
        .height(Fill)
        .into()
}
