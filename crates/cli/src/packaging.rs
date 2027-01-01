use crate::{
    ExamCmd, Failure, PackageCmd, PlanCmd, ProductArgs, Response, Result, Settings, files, lab,
    pack, report,
};
use bloatmark_i18n::Lang;
use pack::{exam::Status, view};
use serde_json::json;
use std::path::Path;

/// Overwrite only the fields named on the command line. The icon is stored
/// separately, once the plan and its store are known to be valid.
fn product(base: pack::Product, args: ProductArgs) -> pack::Product {
    pack::Product {
        name: args.name.unwrap_or(base.name),
        publisher: args.publisher.unwrap_or(base.publisher),
        website: args.website.unwrap_or(base.website),
        support: args.support.unwrap_or(base.support),
        icon: base.icon,
    }
}

/// Files that can never join the package, with the reason. Nothing is left
/// out silently.
fn left_out(plan: &pack::Plan) -> serde_json::Value {
    pack::left_out(plan)
        .into_iter()
        .map(|i| {
            let entry = &plan.entries[i];
            json!({"path": pack::visible(&entry.target), "reason": entry.reason})
        })
        .collect()
}

/// `NAME|TARGET|ARGUMENTS`. A name or a path cannot contain the separator.
fn shortcut(text: &str) -> Result<pack::Shortcut> {
    let mut parts = text.splitn(3, '|');
    match (parts.next(), parts.next()) {
        (Some(name), Some(target)) => Ok(pack::Shortcut {
            name: name.into(),
            target: target.into(),
            arguments: parts.next().unwrap_or_default().into(),
        }),
        _ => Err(Failure::input(
            "expected --shortcut \"NAME|app/Program.exe|ARGUMENTS\"",
        )),
    }
}

fn decide_pending(
    plan: &Path,
    decision: pack::Decision,
    actor: &str,
    note: &str,
    out: &Path,
) -> Result<Response> {
    let mut p = pack::Plan::load(plan)?;
    let (ids, skipped): (Vec<_>, Vec<_>) = p
        .entries
        .iter()
        .filter(|e| e.decision == pack::Decision::Review)
        .map(|e| {
            let allowed = decision != pack::Decision::Include || pack::can_include(e, &p.kind);
            (allowed, e.evidence_id.clone())
        })
        .partition(|(allowed, _)| *allowed);
    let ids: Vec<_> = ids.into_iter().map(|(_, id)| id).collect();
    if ids.is_empty() {
        return Err(Failure::input("no undecided entry accepts this decision"));
    }
    p.decide_batch(&ids, decision, actor, note)?;
    let mut response = save(&p, out)?;
    response.value["skipped"] = json!(skipped.iter().map(|(_, id)| id).collect::<Vec<_>>());
    response.value["left_out"] = left_out(&p);
    Ok(response)
}

fn save(plan: &pack::Plan, path: &Path) -> Result<Response> {
    files::ensure_parent(path)?;
    plan.save(path)?;
    let saved = pack::Plan::load(path)?;
    let mut normalized = plan.clone();
    normalized
        .entries
        .sort_by(|a, b| a.evidence_id.cmp(&b.evidence_id));
    if saved != normalized {
        return Err(Failure::new(6, "exported and reopened plans differ"));
    }
    Response::document(
        json!({"plan":path,"kind":plan.kind,"decisions":plan.history.len(),"lint":saved.lint()}),
    )
}

fn show(msi: &Path, out: Option<&Path>, lang: Lang) -> Result<Response> {
    let contents = view::open(msi).map_err(pack::Error::from)?;
    let mut value = contents.document();
    if let Some(out) = out {
        files::write(out, bloatmark_report::msi::show(&contents, lang))?;
        value["report"] = json!(out);
    }
    Response::document(value)
}

fn compare(before: &Path, after: &Path, out: Option<&Path>, lang: Lang) -> Result<Response> {
    let open = |path| view::open(path).map_err(pack::Error::from);
    let (before, after) = (open(before)?, open(after)?);
    let comparison = view::compare(&before, &after);
    let mut value = comparison.document(&before, &after);
    if let Some(out) = out {
        let page = bloatmark_report::msi::compare(&before, &after, &comparison, lang);
        files::write(out, page)?;
        value["report"] = json!(out);
    }
    Response::document(value)
}

fn exam(cmd: ExamCmd, lang: Lang) -> Result<Response> {
    match cmd {
        ExamCmd::Prepare {
            msi,
            name,
            previous,
            parameters,
            program,
            out,
        } => {
            let job = pack::exam::prepare(&pack::exam::Request {
                name: &name,
                current: &msi,
                previous: previous.as_deref(),
                parameters: &parameters,
                program: program.as_deref(),
                out: &out,
            })?;
            Response::document(json!({
                "status": "prepared", "folder": out.join(&name), "job": job
            }))
        }
        ExamCmd::Report { result, out } => {
            let exam = pack::exam::read_result(&result)?;
            let status = exam.status();
            let mut value = json!({"status": status, "result": exam});
            if let Some(out) = out {
                files::write(&out, bloatmark_report::exam::page(&exam, lang))?;
                value["report"] = json!(out);
            }
            let code = match status {
                Status::Passed | Status::Attention | Status::NotApplicable => 0,
                Status::NotRun => 3,
                Status::Failed => 7,
            };
            Response::status(code, value)
        }
    }
}

pub fn plan(cmd: PlanCmd, settings: &Settings) -> Result<Response> {
    match cmd {
        PlanCmd::Lint { plan } => {
            let p = pack::Plan::load(&plan)?;
            let lint = p.lint();
            let mut value = serde_json::to_value(&lint)?;
            value["kind"] = json!(p.kind);
            Response::status(if lint.build_allowed { 0 } else { 6 }, value)
        }
        PlanCmd::Decide {
            plan,
            id,
            decision,
            actor,
            note,
            out,
        } => {
            let mut p = pack::Plan::load(&plan)?;
            p.decide(&id, decision, &actor, &note)?;
            save(&p, &out)
        }
        PlanCmd::DecidePending {
            plan,
            decision,
            actor,
            note,
            out,
        } => decide_pending(&plan, decision, &actor, &note, &out),
        PlanCmd::Product {
            plan,
            product: args,
            no_icon,
            shortcut: shortcuts,
            no_shortcuts,
            out,
        } => {
            let mut p = pack::Plan::load(&plan)?;
            let base = p.product.take().ok_or_else(|| {
                Failure::input("this plan has no product data, import the folder again")
            })?;
            let icon = args
                .icon
                .as_deref()
                .map(|path| pack::store_icon(settings.stores.locate(&p), path))
                .transpose()?;
            let mut edited = product(base, args);
            edited.icon = icon.or(edited.icon.filter(|_| !no_icon));
            p.product = Some(edited);
            if no_shortcuts || !shortcuts.is_empty() {
                p.shortcuts = shortcuts
                    .iter()
                    .map(|text| shortcut(text))
                    .collect::<Result<_>>()?;
            }
            save(&p, &out)
        }
        PlanCmd::Reapply {
            plan,
            previous,
            actor,
            out,
        } => {
            let mut p = pack::Plan::load(&plan)?;
            let old = pack::Plan::load(&previous)?;
            let imported = (p.product.clone(), p.shortcuts.clone());
            p.reapply(&old, &actor)?;
            let mut response = save(&p, &out)?;
            // The earlier product data wins over the options of the new import.
            response.value["product_replaced"] = json!(imported != (p.product, p.shortcuts));
            Ok(response)
        }
    }
}

pub fn package(cmd: PackageCmd, settings: &Settings) -> Result<Response> {
    match cmd {
        PackageCmd::Plan { series, out } => save(&settings.series_plan(&series)?, &out),
        PackageCmd::Portable {
            root,
            app_id,
            version,
            authorized,
            product: args,
            out,
        } => {
            if out.try_exists()? {
                return Err(Failure::input("output file exists"));
            }
            if !authorized {
                return Err(Failure::new(6, "explicit --authorized consent is required"));
            }
            let store = settings.stores.main().to_owned();
            let base = pack::Product {
                name: app_id.clone(),
                ..Default::default()
            };
            let icon = args.icon.clone();
            let mut plan = pack::import(&pack::Import {
                root: &root,
                store: &store,
                app_id: &app_id,
                version: &version,
                product: product(base, args),
                authorized,
            })?;
            // The import has refused a store that overlaps the input folder,
            // so writing the icon cannot change the program being packaged.
            if let (Some(path), Some(product)) = (icon, &mut plan.product) {
                product.icon = Some(pack::store_icon(&store, &path)?);
            }
            let mut response = save(&plan, &out)?;
            response.value["left_out"] = left_out(&plan);
            Ok(response)
        }
        PackageCmd::Export {
            plan,
            format,
            out,
            executable,
        } => {
            let plan = pack::Plan::load(&plan)?;
            let store = settings.stores.locate(&plan);
            match format.as_str() {
                "wix" => Response::document(pack::export_wix(&plan, store, &out)?),
                "msix" => Response::document(pack::export_msix(
                    &plan,
                    store,
                    &out,
                    &executable.ok_or_else(|| {
                        Failure::input("MSIX requires --executable app/Program.exe")
                    })?,
                )?),
                _ => Err(Failure::input("expected wix or msix")),
            }
        }
        PackageCmd::Build { plan, backend, out } => {
            let plan = pack::Plan::load(&plan)?;
            let result = pack::build(&plan, settings.stores.locate(&plan), &out, &backend)?;
            Response::document(result)
        }
        PackageCmd::Verify {
            build,
            lab: profile,
            out,
        } => {
            if let Some(p) = profile {
                let info = lab::validate(&p)?;
                if info.lab_profile != "win11-verify-v1" {
                    return Err(Failure::input(
                        "a separate verification profile is required",
                    ));
                }
            }
            let v = pack::verification(&build)?;
            if let Some(out) = out {
                files::output(&out, |dir| {
                    files::json(&dir.join("verification.json"), &v)?;
                    for (name, default, lang) in report::pages(settings.lang) {
                        files::write(&dir.join(name), report::verification(&v, lang, default))?;
                    }
                    Ok(())
                })?;
            }
            let code = match v.status.as_str() {
                "passed" => 0,
                "not_run" => 3,
                "failed" => 7,
                _ => 4,
            };
            Response::status(code, v)
        }
        PackageCmd::Exam(cmd) => exam(cmd, settings.lang),
        PackageCmd::Inspect { msi } => Response::document(pack::inspect(&msi)?),
        PackageCmd::Show { msi, out } => show(&msi, out.as_deref(), settings.lang),
        PackageCmd::Compare { before, after, out } => {
            compare(&before, &after, out.as_deref(), settings.lang)
        }
        PackageCmd::Transform {
            msi,
            property,
            value,
            out,
        } => Response::document(pack::transform(&msi, &out, &property, &value)?),
        PackageCmd::Intune { msi, out } => Response::document(pack::export_intune(&msi, &out)?),
    }
}
