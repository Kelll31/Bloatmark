use super::product::labeled;
use super::widgets::{caps, check, compact, field, meta, path, scroll};
use super::{Dialog, El, Field, List, Message as M, Page, Pick, State, labels};
use crate::ui::{Kind, Ui};
use bloatmark_packaging::{Decision, Rejected, msi_version, valid_product_id};
use iced::widget::{Column, container, mouse_area, opaque, row, space, stack};
use iced::{Alignment, Border, Color, Fill};

impl State {
    pub(super) fn overlay<'a>(&'a self, ui: Ui, base: El<'a>) -> El<'a> {
        let dim = container(space())
            .center(Fill)
            .style(|_| container::Style::default().background(Color::from_rgba(0., 0., 0., 0.57)));
        let shade = opaque(mouse_area(dim).on_press(M::Dismiss));
        let style = move |_: &iced::Theme| container::Style {
            background: Some(ui.p.bg.into()),
            border: Border {
                width: 1.,
                radius: 8.into(),
                color: ui.p.edge,
            },
            ..Default::default()
        };
        let Some(dialog) = self.dialog.as_ref() else {
            return base;
        };
        let panel = container(scroll(ui, self.dialog_view(ui, dialog)).width(Fill))
            .style(style)
            // Keep the full 64-digit fingerprint on a single line at 12 px.
            .width(if matches!(dialog, Dialog::Export) {
                524
            } else {
                468
            })
            .max_height(ui.height - 32.)
            .padding(20)
            .id(crate::ui::DIALOG);
        let overlay = container(opaque(panel)).center(Fill);
        // Keep the viewport, but never let a click behind a confirmation edit a draft.
        stack![base.map(|_| M::Tick), shade, overlay]
            .width(Fill)
            .height(Fill)
            .into()
    }

    fn dialog_view<'a>(&'a self, ui: Ui, dialog: &'a Dialog) -> El<'a> {
        let t = |key| ui.t(key);
        let buttons = |ok: &str, kind: Kind, enabled: bool| {
            row![
                compact(ui, t("studio_cancel"), Kind::Ghost, Some(M::Dismiss)),
                space().width(Fill),
                compact(ui, ok, kind, enabled.then_some(M::Confirm))
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        };
        let p = &self.project;
        let mut content = Column::new()
            .width(Fill)
            .spacing(12)
            .padding(iced::padding::right(3));
        match dialog {
            Dialog::Open(_) | Dialog::Draft => {
                content = content
                    .push(ui.heading(t("studio_discard_unsaved_decisions")))
                    .push(ui.text(t("studio_unsaved_hint")));
                if let Dialog::Open(file) = dialog {
                    content = content.push(path(ui, file.to_string_lossy()));
                }
                content = content.push(buttons(t("studio_discard"), Kind::Danger, true));
            }
            Dialog::Export => {
                content = content
                    .push(ui.heading(t("studio_export_plan")))
                    .push(ui.bold(format!("{}  ·  {}", p.plan.app_id, p.plan.version)))
                    .push(meta(ui, t("editor_export_help")))
                    .push(ui.rule())
                    .push(meta(
                        ui,
                        format!(
                            "{} {}   ·   {} {}",
                            p.index.include,
                            t("studio_included_count"),
                            p.index.exclude,
                            t("studio_excluded_count")
                        ),
                    ))
                    .push(
                        ui.bold(format!("{} {}", p.index.review, t("studio_to_review")))
                            .color(if p.index.review == 0 {
                                ui.p.sea
                            } else {
                                ui.p.gold
                            }),
                    )
                    .push(
                        row![
                            caps(ui, t("studio_source_digest")),
                            compact(
                                ui,
                                t("studio_copy"),
                                Kind::Link,
                                Some(M::Copy(p.plan.source_sha256.clone()))
                            )
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    )
                    .push(path(ui, &p.plan.source_sha256));
                if p.synthetic() || p.captured() {
                    content = content.push(meta(
                        ui,
                        t(if p.synthetic() {
                            "studio_demo_build_disabled"
                        } else {
                            "studio_draft_build_disabled"
                        }),
                    ));
                }
                content = content.push(buttons(t("editor_save_copy"), Kind::Primary, true));
            }
            Dialog::Rejected(files) => return self.rejected_view(ui, files),
            Dialog::Skipped(ids) => return self.skipped_view(ui, ids),
            Dialog::Batch(ids, decision, skipped) => {
                let include = *decision == Decision::Include;
                let rows = self.windows.list(ui, List::Batch, ids.len(), |i| {
                    let e = &p.plan.entries[ids[i]];
                    container(
                        ui.text(format!("{} · {}", e.evidence_id, e.target))
                            .size(13),
                    )
                    .center_y(Fill)
                    .into()
                });
                content = content
                    .push(ui.heading(t(if include {
                        "editor_include_selected"
                    } else {
                        "studio_exclude_selected_entries"
                    })))
                    .push(meta(
                        ui,
                        format!(
                            "{}  {}",
                            t(if include {
                                "editor_entries_to_include"
                            } else {
                                "studio_entries_to_exclude"
                            }),
                            ids.len()
                        ),
                    ))
                    .push(container(rows).height((ids.len() as f32 * 38.).min(220.)));
                if *skipped > 0 {
                    content = content.push(
                        ui.text(format!("{}  {skipped}", t("editor_cannot_include")))
                            .size(13)
                            .color(ui.p.gold),
                    );
                }
                let (label, kind) = if include {
                    ("studio_include", Kind::Primary)
                } else {
                    ("studio_exclude", Kind::Danger)
                };
                content = content
                    .push(field(ui, t("studio_note_hint"), &self.note, M::Note))
                    .push(buttons(t(label), kind, !ids.is_empty()));
            }
            Dialog::Reuse(preview) => {
                let matched = preview.matches.len();
                let changed = preview.changed_hashes.len();
                content = content
                    .push(ui.heading(t("studio_reuse_reviewed_decisions")))
                    .push(meta(ui, t("studio_reuse_requirements")))
                    .push(ui.text(format!(
                        "{}  {matched}\n{}  {changed}\n{}  {}",
                        t("studio_reuse_preview"),
                        t("studio_reuse_digest_changed"),
                        t("studio_reuse_remaining"),
                        preview.remaining
                    )));
                if matched + changed > 0 {
                    let rows = self.windows.list(ui, List::Reuse, matched + changed, |k| {
                        let (i, label, color) = if let Some(&(i, d)) = preview.matches.get(k) {
                            (i, labels::state(ui.lang, d), ui.p.sea)
                        } else {
                            (preview.changed_hashes[k - matched], "Δ SHA-256", ui.p.coral)
                        };
                        container(
                            ui.text(format!("{label} · {}", p.plan.entries[i].target))
                                .size(13)
                                .color(color),
                        )
                        .center_y(Fill)
                        .into()
                    });
                    content = content
                        .push(container(rows).height(((matched + changed) as f32 * 38.).min(220.)));
                }
                if matched == 0 {
                    content = content.push(meta(ui, t("studio_reuse_none")));
                }
                if preview.product {
                    content = content.push(meta(ui, t("editor_reuse_product")));
                }
                content = content.push(buttons(
                    t("studio_reuse_decisions"),
                    Kind::Primary,
                    matched > 0 || preview.product,
                ));
            }
            Dialog::Menu => {
                content = content.push(ui.heading(t("editor_project")));
                for (key, action) in [
                    ("studio_open", M::Pick(Pick::Plan)),
                    ("editor_from_folder", M::Portable),
                    ("editor_changes", M::Page(Page::Changes)),
                    ("studio_snapshots", M::Page(Page::Capture)),
                    ("studio_history", M::Page(Page::History)),
                    ("editor_product", M::Page(Page::Product)),
                    ("studio_build_package", M::Page(Page::Build)),
                    ("studio_verification", M::Page(Page::Checks)),
                ] {
                    content = content.push(
                        ui.button(t(key), Kind::Secondary)
                            .width(Fill)
                            .on_press(action),
                    );
                }
                content = content.push(compact(
                    ui,
                    t("studio_dismiss"),
                    Kind::Ghost,
                    Some(M::Dismiss),
                ));
            }
            Dialog::Portable => {
                let portable = &self.portable;
                let (id, version) = (portable.app_id.trim(), portable.version.trim());
                content = content
                    .push(ui.heading(t("studio_new_portable_project")))
                    .push(meta(ui, t("studio_portable_intro")))
                    .push(compact(
                        ui,
                        t("studio_choose_application_folder"),
                        Kind::Secondary,
                        Some(M::Pick(Pick::Folder)),
                    ));
                if let Some(root) = &portable.root {
                    content = content.push(path(ui, root.to_string_lossy()));
                }
                content = content
                    .push(
                        row![
                            labeled(
                                ui,
                                t("editor_product_name"),
                                field(ui, "", &portable.name, |v| M::Import(Field::Name, v))
                            ),
                            labeled(
                                ui,
                                t("editor_publisher"),
                                field(
                                    ui,
                                    t("editor_publisher_example"),
                                    &portable.publisher,
                                    |v| M::Import(Field::Publisher, v)
                                )
                            )
                        ]
                        .spacing(10),
                    )
                    .push(
                        row![
                            labeled(
                                ui,
                                t("studio_product_id"),
                                field(ui, "my-app", &portable.app_id, |v| {
                                    M::Import(Field::AppId, v)
                                })
                            ),
                            labeled(
                                ui,
                                t("studio_version"),
                                field(ui, "1.0.0", &portable.version, |v| {
                                    M::Import(Field::Version, v)
                                })
                            )
                        ]
                        .spacing(10),
                    )
                    .push(meta(ui, t("editor_product_id_hint")).color(
                        if id.is_empty() || valid_product_id(id) {
                            ui.p.muted
                        } else {
                            ui.p.gold
                        },
                    ));
                if !version.is_empty() && !msi_version(version) {
                    content = content.push(meta(ui, t("editor_version_hint")).color(ui.p.gold));
                }
                content = content
                    .push(
                        row![
                            caps(ui, t("studio_local_object_store")),
                            space().width(Fill),
                            compact(
                                ui,
                                t("studio_choose"),
                                Kind::Ghost,
                                Some(M::Pick(Pick::Store))
                            )
                        ]
                        .align_y(Alignment::Center),
                    )
                    .push(path(
                        ui,
                        portable
                            .store
                            .as_ref()
                            .map_or(self.stores.main(), |path| path)
                            .to_string_lossy(),
                    ))
                    .push(check(
                        ui,
                        t("studio_portable_permission"),
                        portable.authorized,
                        M::Authorized,
                    ));
                if self.dirty() {
                    content = content.push(check(
                        ui,
                        t("studio_portable_discard"),
                        portable.discard_previous,
                        M::Replace,
                    ));
                }
                let enabled = portable.root.is_some()
                    && valid_product_id(id)
                    && msi_version(version)
                    && portable.authorized
                    && (!self.dirty() || portable.discard_previous);
                content = content.push(buttons(t("studio_create_plan"), Kind::Primary, enabled));
            }
        }
        content.into()
    }

    /// Every file that stopped the import at once, not only the first one.
    fn rejected_view<'a>(&'a self, ui: Ui, files: &'a [Rejected]) -> El<'a> {
        let rows = self.windows.list(ui, List::Notes, files.len(), |i| {
            let file = &files[i];
            note_row(
                ui,
                &bloatmark_packaging::visible(&file.path),
                labels::rejection(ui.lang, file.reason),
                ui.p.coral,
            )
        });
        iced::widget::column![
            ui.heading(ui.t("editor_import_stopped")),
            meta(
                ui,
                format!("{}  {}", ui.t("editor_import_stopped_hint"), files.len())
            ),
            container(rows).height((files.len() as f32 * 38.).min(300.)),
            row![
                compact(ui, ui.t("studio_dismiss"), Kind::Ghost, Some(M::Dismiss)),
                space().width(Fill),
                copy_list(
                    ui,
                    files.iter().map(|f| {
                        let path = bloatmark_packaging::visible(&f.path);
                        (path, labels::rejection(ui.lang, f.reason))
                    })
                ),
                compact(
                    ui,
                    ui.t("editor_back_to_import"),
                    Kind::Primary,
                    Some(M::Confirm)
                )
            ]
        ]
        .spacing(12)
        .width(Fill)
        .into()
    }

    fn skipped_view<'a>(&'a self, ui: Ui, ids: &'a [usize]) -> El<'a> {
        let rows = self.windows.list(ui, List::Notes, ids.len(), |i| {
            let entry = &self.project.plan.entries[ids[i]];
            note_row(
                ui,
                entry.target.strip_prefix("app/").unwrap_or(&entry.target),
                labels::reason(ui.lang, &entry.reason),
                ui.p.gold,
            )
        });
        iced::widget::column![
            ui.heading(ui.t("editor_left_out")),
            meta(
                ui,
                format!("{}  {}", ui.t("editor_left_out_hint"), ids.len())
            ),
            container(rows).height((ids.len() as f32 * 38.).min(300.)),
            row![
                space().width(Fill),
                copy_list(
                    ui,
                    ids.iter().map(|&i| {
                        let entry = &self.project.plan.entries[i];
                        (entry.target.clone(), labels::reason(ui.lang, &entry.reason))
                    })
                ),
                compact(
                    ui,
                    ui.t("editor_understood"),
                    Kind::Primary,
                    Some(M::Dismiss)
                )
            ]
            .spacing(8)
        ]
        .spacing(12)
        .width(Fill)
        .into()
    }
}

/// Rows shorten long paths, so the whole list can be copied.
fn copy_list<'a, 'b>(ui: Ui, files: impl Iterator<Item = (String, &'b str)>) -> El<'a> {
    let text = files.fold(String::new(), |text, (path, reason)| {
        text + &path + "\t" + reason + "\n"
    });
    compact(
        ui,
        ui.t("editor_copy_list"),
        Kind::Ghost,
        Some(M::Copy(text)),
    )
}

fn note_row<'a>(ui: Ui, file: &str, reason: &str, color: Color) -> El<'a> {
    row![
        ui.text(labels::shorten(file, 34)).size(13).width(Fill),
        ui.text(reason.to_owned()).size(12).color(color)
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .height(Fill)
    .into()
}
