use super::widgets::{
    ROW, SEARCH, caps, check, compact, field, icon_button, meta, scroll, separator, tag,
};
use super::{El, Filter, Layer, List, Message as M, Page, Pick, Sort, State, labels};
use crate::ui::{Kind, Ui};
use bloatmark_packaging::Decision;
use iced::widget::{Row, column, container, row, space, text};
use iced::{Alignment, Border, Color, Fill};

impl State {
    pub(super) fn workspace(&self, ui: Ui) -> El<'_> {
        let content = match self.page {
            Page::Changes => self.changes(ui),
            Page::History => self.history(ui),
            Page::Capture => self.snapshots(ui),
            Page::Product => self.product_page(ui),
            Page::Build => self.build(ui),
            Page::Checks => self.checks(ui),
        };
        let mut layout = column![self.hero(ui), ui.rule()];
        if let Some(job) = self.running {
            layout =
                layout.push(container(ui.bold(job.title(ui)).color(ui.p.gold)).padding([7, 0]));
        } else if let Some((note, error)) = &self.notice {
            let color = if *error { ui.p.coral } else { ui.p.sea };
            layout = layout.push(
                row![
                    container(scroll(ui, ui.text(note).size(13).color(color).width(Fill)))
                        .max_height(52)
                        .width(Fill),
                    compact(
                        ui,
                        ui.t("studio_dismiss"),
                        Kind::Ghost,
                        Some(M::CloseNotice)
                    )
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        let base = layout
            .push(content)
            .push(ui.rule())
            .push(self.status(ui))
            .width(Fill)
            .height(Fill);
        if self.modal() {
            self.overlay(ui, base.into())
        } else {
            base.into()
        }
    }

    fn hero(&self, ui: Ui) -> El<'_> {
        let plan = &self.project.plan;
        let demo = self.is_demo();
        let name = if demo && plan.app_id == "demo.cedar" {
            "Cedar"
        } else {
            plan.product
                .as_ref()
                .map(|product| product.name.as_str())
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(&plan.app_id)
        };
        let icon = container(ui.icon(
            if demo { "tree" } else { "box" },
            22.,
            if demo { ui.p.cream } else { ui.p.sea },
        ))
        .center(34)
        .style(move |_| container::Style {
            background: Some(
                if demo {
                    Color::from_rgb8(35, 121, 88)
                } else {
                    ui.p.raised
                }
                .into(),
            ),
            border: Border {
                radius: 6.into(),
                ..Default::default()
            },
            ..Default::default()
        });
        let name_len = (((ui.width - 670.) / 14.) as usize).clamp(14, 32);
        let mut title = row![
            icon,
            ui.bold(labels::shorten(name, name_len)).size(22),
            tag(ui, labels::shorten(&plan.version, 15), ui.p.muted),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if self.dirty() {
            title = title.push(
                ui.text(format!("●  {}", ui.t("studio_unsaved")))
                    .color(ui.p.gold)
                    .size(12),
            );
        }
        let actions = row![
            compact(
                ui,
                ui.t("studio_open"),
                Kind::Ghost,
                (!self.busy()).then_some(M::Pick(Pick::Plan))
            ),
            icon_button(
                ui,
                "dl",
                ui.t("studio_export_plan"),
                Kind::Secondary,
                (!self.busy()).then_some(M::Export)
            ),
            if self.page == Page::Build {
                compact(
                    ui,
                    ui.t("studio_verification"),
                    Kind::Secondary,
                    Some(M::Page(Page::Checks)),
                )
            } else {
                icon_button(
                    ui,
                    "box",
                    ui.t("editor_build_msi"),
                    Kind::Primary,
                    (!self.busy()).then_some(M::Page(Page::Build)),
                )
            },
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        container(
            row![title, space().width(Fill), actions]
                .spacing(10)
                .align_y(Alignment::Center),
        )
        .height(60)
        .width(Fill)
        .align_y(Alignment::Center)
        .into()
    }

    fn status(&self, ui: Ui) -> El<'_> {
        let plan = &self.project.plan;
        let source = ui.t(if self.is_demo() {
            "studio_synthetic_plan"
        } else if self.project.captured() {
            "studio_snapshot_draft"
        } else {
            "studio_local_plan"
        });
        let gate = self.project.build_allowed();
        let label = ui.t(if gate {
            "studio_plan_eligible"
        } else {
            "studio_build_blocked"
        });
        let scope = labels::scope(ui.lang, &plan.scope);
        let mut status = row![
            ui.icon("box", 14., ui.p.muted),
            meta(ui, source),
            meta(ui, "/"),
            ui.mono(&plan.arch).size(12).color(ui.p.muted),
            meta(ui, scope)
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        status = status.push(space().width(Fill));
        if !gate && ui.width >= 1120. {
            status = status.push(meta(
                ui,
                ui.t(if self.is_demo() {
                    "studio_demo_no_payload"
                } else if self.project.captured() {
                    "studio_draft_no_payload"
                } else {
                    "studio_resolve_blockers"
                }),
            ));
        }
        status =
            status.push(
                ui.bold(label)
                    .size(12)
                    .color(if gate { ui.p.sea } else { ui.p.gold }),
            );
        container(status)
            .height(30)
            .width(Fill)
            .align_y(Alignment::Center)
            .into()
    }

    pub(super) fn page_title<'a>(&self, ui: Ui, title: &str) -> El<'a> {
        row![
            compact(
                ui,
                format!("←  {}", ui.t("editor_changes")),
                Kind::Secondary,
                Some(M::Page(Page::Changes))
            ),
            ui.heading(title),
            space().width(Fill),
            compact(ui, ui.t("editor_project"), Kind::Ghost, Some(M::Menu)),
        ]
        .align_y(Alignment::Center)
        .spacing(14)
        .into()
    }

    fn changes(&self, ui: Ui) -> El<'_> {
        let index = &self.project.index;
        let sidebar = (ui.width * 0.16).clamp(190., 220.).floor();
        let details = (ui.width * 0.27).clamp(330., 380.).floor();
        let gap = if ui.width >= 1180. { 16. } else { 12. };
        let width = (ui.width - sidebar - details - 2. - gap * 2.).max(440.);
        let title = row![
            ui.heading(ui.t("editor_changes")),
            ui.mono(format!(
                "{} / {}",
                index.visible.len(),
                self.project.plan.entries.len()
            ))
            .size(12)
            .color(ui.p.muted),
            space().width(Fill),
            current_layer_buttons(self, ui),
        ]
        .align_y(Alignment::Center)
        .spacing(9);
        let search = field(ui, ui.t("editor_search"), &index.query, M::Query)
            .id(SEARCH)
            .on_submit(M::Inspector);
        let mut toolbar = row![search].spacing(5).align_y(Alignment::Center);
        if self.project.can_undo() {
            toolbar = toolbar.push(compact(
                ui,
                ui.t("studio_undo"),
                Kind::Secondary,
                Some(M::Undo),
            ));
        }
        if !index.query.is_empty() || index.filter != Filter::All || index.layer != Layer::All {
            toolbar = toolbar.push(compact(
                ui,
                ui.t("studio_reset"),
                Kind::Ghost,
                Some(M::Reset),
            ));
        }
        let mut center = column![title, toolbar].width(Fill).height(Fill).spacing(9);
        if !index.marked.is_empty() {
            center = center.push(
                row![
                    meta(
                        ui,
                        format!("{}  {}", ui.t("studio_selected"), index.marked.len())
                    ),
                    space().width(Fill),
                    compact(ui, ui.t("studio_clear"), Kind::Ghost, Some(M::ClearMarked)),
                    compact(
                        ui,
                        ui.t("studio_include"),
                        Kind::Secondary,
                        Some(M::DecideMarked(Decision::Include))
                    ),
                    compact(
                        ui,
                        ui.t("studio_exclude"),
                        Kind::Danger,
                        Some(M::DecideMarked(Decision::Exclude))
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        center = center.push(self.table(ui, width));
        // Reserve the largest possible viewport when reviewing long lists.
        // On small projects surface the first actionable issues alongside the rows.
        let required = 366.
            + index.visible.len() as f32 * ROW
            + if index.marked.is_empty() { 0. } else { 37. }
            + if self.notice.is_some() { 52. } else { 0. };
        if ui.height >= required {
            center = center.push(self.summary(ui));
        }
        row![
            container(self.project_tree(ui))
                .width(sidebar)
                .height(Fill)
                .padding(iced::padding::right(gap).vertical(12.)),
            separator(ui),
            container(center)
                .width(Fill)
                .height(Fill)
                .padding([12., gap]),
            separator(ui),
            container(self.inspector(ui))
                .width(details)
                .height(Fill)
                .padding(iced::padding::left(gap).vertical(12.)),
        ]
        .width(Fill)
        .height(Fill)
        .into()
    }

    fn project_tree(&self, ui: Ui) -> El<'_> {
        let index = &self.project.index;
        let heading = ui
            .action(
                row![
                    caps(ui, ui.t("studio_project")),
                    space().width(Fill),
                    ui.bold("…").size(14).color(ui.p.muted)
                ]
                .align_y(Alignment::Center),
                Kind::Ghost,
            )
            .padding([3, 7])
            .width(Fill)
            .height(26)
            .on_press(M::Menu);
        let mut tree = column![heading].width(Fill).spacing(1);
        let entry = |filter, icon: &str, label: &str, count: usize| {
            let chosen = index.filter == filter;
            let color = if count == 0 && !chosen {
                ui.p.muted
            } else {
                ui.p.text
            };
            let line = row![
                ui.icon(icon, 15., if chosen { ui.p.text } else { ui.p.muted }),
                ui.text(label).size(13).color(color),
                space().width(Fill),
                ui.mono(count.to_string()).size(12).color(ui.p.muted),
            ]
            .spacing(7)
            .align_y(Alignment::Center);
            ui.action(
                container(line).center_y(Fill),
                if chosen { Kind::Selected } else { Kind::Ghost },
            )
            .width(Fill)
            .height(28)
            .padding([3, 7])
            .on_press(M::Filter(filter))
        };
        tree = tree.push(entry(
            Filter::All,
            "list",
            ui.t("studio_all_changes"),
            self.project.plan.entries.len(),
        ));
        for (kind, icon, key) in [
            ("file", "file", "editor_files"),
            ("registry", "key", "studio_registry"),
            ("shortcut", "arrow", "editor_shortcuts"),
            ("service", "off", "studio_service"),
            ("driver", "pc", "studio_driver"),
            ("startup", "play", "studio_startup"),
            ("task", "notes", "studio_task"),
            ("user_data", "bin", "studio_user_data"),
        ] {
            let count = index.counts.get(kind).copied().unwrap_or_default();
            if count != 0 || matches!(kind, "file" | "registry" | "shortcut") {
                tree = tree.push(entry(Filter::Kind(kind), icon, ui.t(key), count));
            }
        }
        tree = tree.push(
            container(caps(ui, ui.t("editor_decision")))
                .padding(iced::padding::left(7).top(8.).bottom(3.)),
        );
        for (filter, icon, label, count) in [
            (
                Filter::Review,
                "info",
                ui.t("studio_needs_review"),
                index.review,
            ),
            (
                Filter::Exclude,
                "close",
                ui.t("studio_excluded"),
                index.exclude,
            ),
            (
                Filter::Include,
                "tick",
                ui.t("studio_included"),
                index.include,
            ),
            (
                Filter::Blockers,
                "off",
                ui.t("studio_only_blockers"),
                index.blocked,
            ),
        ] {
            tree = tree.push(entry(filter, icon, label, count));
        }
        tree = tree
            .push(space().height(7))
            .push(ui.rule())
            .push(space().height(6));
        for (icon, label, action) in [
            ("edit", "editor_product", M::Page(Page::Product)),
            ("notes", "studio_history", M::Page(Page::History)),
            ("pc", "studio_snapshots", M::Page(Page::Capture)),
            ("tick", "studio_verification", M::Page(Page::Checks)),
            ("box", "editor_from_folder", M::Portable),
        ] {
            let mut item = row![
                ui.icon(icon, 15., ui.p.muted),
                ui.text(ui.t(label)).size(13)
            ]
            .align_y(Alignment::Center)
            .spacing(7);
            if label == "studio_history" && !self.project.plan.history.is_empty() {
                item = item.push(space().width(Fill)).push(
                    ui.mono(self.project.plan.history.len().to_string())
                        .size(12)
                        .color(ui.p.muted),
                );
            }
            tree = tree.push(
                ui.action(container(item).center_y(Fill), Kind::Ghost)
                    .width(Fill)
                    .height(28)
                    .padding([3, 7])
                    .on_press(action),
            );
        }
        scroll(ui, tree).height(Fill).into()
    }

    fn summary(&self, ui: Ui) -> El<'_> {
        let plan = &self.project.plan;
        let issues = &self.project.lint.blockers;
        let total = plan.entries.len();
        let decided = total.saturating_sub(self.project.index.review);
        let title = row![
            ui.bold(ui.t("studio_plan_checks")).size(13),
            space().width(Fill),
            meta(
                ui,
                format!("{}  {decided} / {total}", ui.t("editor_decided"))
            ),
            compact(ui, ui.t("studio_recheck_plan"), Kind::Ghost, Some(M::Check)),
        ]
        .align_y(Alignment::Center)
        .spacing(9);
        let mut block = column![ui.rule(), title].spacing(5).width(Fill);
        if issues.is_empty() {
            block = block.push(
                ui.text(ui.t("studio_plan_checks_passed"))
                    .size(13)
                    .color(ui.p.sea),
            );
        }
        for issue in issues.iter().take(2) {
            let label = labels::shared(ui.lang, "blocker", &issue.code, &issue.message);
            let name = issue
                .evidence_id
                .as_deref()
                .map(|id| labels::shorten(id, 12))
                .unwrap_or_else(|| ui.t("studio_plan").into());
            let mut line = row![
                ui.icon("info", 14., ui.p.gold),
                ui.mono(name).size(12).width(92).color(ui.p.muted),
                ui.text(label).size(12).width(Fill)
            ]
            .align_y(Alignment::Center)
            .spacing(7);
            if let Some(id) = &issue.evidence_id {
                line = line.push(compact(
                    ui,
                    ui.t("studio_inspector"),
                    Kind::Link,
                    Some(
                        if self.project.index.selection == self.project.index.by_id.get(id).copied()
                        {
                            M::Inspector
                        } else {
                            M::Reveal(id.clone())
                        },
                    ),
                ));
            }
            block = block.push(container(line).height(30).align_y(Alignment::Center));
        }
        block.into()
    }

    pub(super) fn reviewed_filter(&self) -> bool {
        let i = &self.project.index;
        i.review == 0
            && i.query.is_empty()
            && matches!(i.filter, Filter::Review | Filter::Blockers)
            && i.visible.is_empty()
    }

    fn table(&self, ui: Ui, width: f32) -> El<'_> {
        let index = &self.project.index;
        let show_size = self.project.plan.kind == "portable";
        let show_kind = width >= 580.;
        let show_source = width >= if show_size { 825. } else { 745. };
        let show_rule = width >= if show_size { 1020. } else { 935. };
        let show_id = width >= 590. || !show_size;
        let decision_width = 114.;
        let sort = |order: Sort, label: &str| {
            let active = index.sort == order;
            let ink = if active { ui.p.blue } else { ui.p.muted };
            let next = if active { Sort::Attention } else { order };
            ui.action(caps(ui, label).color(ink), Kind::Ghost)
                .padding([4, 0])
                .height(29)
                .on_press(M::Sort(next))
        };
        let mut header = row![
            container(check(
                ui,
                "",
                !index.visible.is_empty() && index.marked.len() == index.visible.len(),
                M::MarkAll
            ))
            .width(23),
            sort(Sort::Path, ui.t("editor_item")).width(Fill)
        ]
        .align_y(Alignment::Center)
        .spacing(8);
        if show_id {
            header = header.push(caps(ui, "ID").width(74));
        }
        if show_kind {
            header = header.push(caps(ui, ui.t("editor_type")).width(102));
        }
        if show_source {
            header = header.push(caps(ui, ui.t("studio_source")).width(126));
        }
        if show_rule {
            header = header.push(caps(ui, ui.t("studio_initial_rule")).width(174));
        }
        if show_size {
            header = header.push(sort(Sort::Size, ui.t("editor_size")).width(78));
        }
        header = header
            .push(sort(Sort::Decision, ui.t("studio_decision_heading")).width(decision_width));
        let header = container(header)
            .padding(iced::padding::left(8).right(7))
            .style(move |_| container::Style::default().background(ui.p.raised))
            .width(Fill);
        if index.visible.is_empty() {
            let completed = self.reviewed_filter();
            let title = if completed {
                "editor_queue_empty"
            } else {
                "studio_no_matching_entries"
            };
            let mut empty = column![
                header,
                ui.rule(),
                space().height(16),
                ui.bold(ui.t(title)),
                compact(
                    ui,
                    ui.t("studio_clear_filters"),
                    Kind::Secondary,
                    Some(M::Reset)
                )
            ]
            .spacing(8);
            if completed {
                empty = empty.push(compact(
                    ui,
                    ui.t("studio_history"),
                    Kind::Link,
                    Some(M::Page(Page::History)),
                ));
            }
            return scroll(ui, empty).height(Fill).into();
        }
        let rows = self
            .windows
            .list(ui, List::Changes, index.visible.len(), |pos| {
                let i = index.visible[pos];
                let entry = &self.project.plan.entries[i];
                let selected = index.selection == Some(i);
                let ink = ui.p.text;
                let decision_color = match entry.decision {
                    Decision::Include => ui.p.sea,
                    Decision::Review => ui.p.gold,
                    Decision::Exclude => ui.p.muted,
                };
                let icon = match entry.kind.as_str() {
                    "registry" => "key",
                    "shortcut" => "arrow",
                    "user_data" => "bin",
                    "service" => "off",
                    _ if entry.target.to_ascii_lowercase().ends_with(".exe") => "app",
                    _ => "file",
                };
                let fixed = 200.
                    + if show_id { 82. } else { 0. }
                    + if show_kind { 110. } else { 0. }
                    + if show_source { 134. } else { 0. }
                    + if show_rule { 182. } else { 0. }
                    + if show_size { 86. } else { 0. };
                let limit = ((width - fixed) / 7.).max(10.) as usize;
                let name = labels::shorten(&entry.target, limit);
                let mut cells = row![
                    ui.icon(icon, 15., ui.p.muted),
                    ui.text(name)
                        .size(13)
                        .color(ink)
                        .width(Fill)
                        .wrapping(text::Wrapping::None),
                ]
                .spacing(8)
                .align_y(Alignment::Center);
                if show_id {
                    cells = cells.push(
                        ui.mono(labels::shorten(&entry.evidence_id, 9))
                            .size(12)
                            .color(ui.p.muted)
                            .width(74),
                    );
                }
                if show_kind {
                    cells = cells.push(
                        ui.text(labels::kind(ui.lang, &entry.kind))
                            .size(12)
                            .color(ui.p.muted)
                            .width(102),
                    );
                }
                if show_source {
                    cells = cells.push(
                        meta(ui, ui.t(labels::source_key(&self.project.plan.kind, entry)))
                            .width(126),
                    );
                }
                if show_rule {
                    cells = cells.push(meta(ui, labels::reason(ui.lang, &entry.reason)).width(174));
                }
                if show_size {
                    cells = cells.push(
                        ui.mono(labels::size(ui.lang, index.sizes[i]))
                            .size(12)
                            .color(ui.p.muted)
                            .width(78),
                    );
                }
                let sign = match entry.decision {
                    Decision::Include => "✓",
                    Decision::Review => "●",
                    Decision::Exclude => "−",
                };
                cells = cells.push(
                    ui.text(format!(
                        "{sign}  {}",
                        labels::state(ui.lang, entry.decision)
                    ))
                    .color(decision_color)
                    .size(12)
                    .width(decision_width),
                );
                let btn = ui
                    .action(container(cells).center_y(Fill).width(Fill), Kind::Ghost)
                    .height(ROW - 1.)
                    .width(Fill)
                    .padding([0, 7])
                    .clip(true)
                    .on_press(M::Select(entry.evidence_id.clone()));
                let marker = container(space())
                    .width(2)
                    .height(ROW - 1.)
                    .style(move |_| {
                        container::Style::default().background(if selected {
                            ui.p.blue
                        } else {
                            Color::TRANSPARENT
                        })
                    });
                let line = row![
                    marker,
                    space().width(6),
                    container(check(
                        ui,
                        "",
                        index.marked.contains(&i),
                        M::Mark(entry.evidence_id.clone())
                    ))
                    .width(24),
                    btn
                ]
                .align_y(Alignment::Center)
                .width(Fill);
                let line = container(line).style(move |_| {
                    container::Style::default().background(if selected {
                        ui.p.selected
                    } else {
                        ui.p.bg
                    })
                });
                column![line, ui.rule()].into()
            });
        column![header, ui.rule(), rows].height(Fill).into()
    }
}

fn current_layer_buttons<'a>(app: &State, ui: Ui) -> El<'a> {
    if app.project.plan.kind == "portable" {
        return tag(ui, ui.t("studio_portable_folder"), ui.p.muted);
    }
    let mut bar = Row::new().spacing(4);
    for (layer, label) in [
        (Layer::All, ui.t("studio_all")),
        (Layer::Install, "S0 → S1"),
        (Layer::Launch, "S1 → S2"),
    ] {
        bar = bar.push(compact(
            ui,
            label,
            if app.project.index.layer == layer {
                Kind::Selected
            } else {
                Kind::Ghost
            },
            Some(M::Layer(layer)),
        ));
    }
    bar.into()
}
