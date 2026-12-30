use crate::{Failure, PackageCmd, PlanCmd, Response, Result, Settings, files, lab, pack, report};
use serde_json::json;
use std::path::Path;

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

pub fn plan(cmd: PlanCmd) -> Result<Response> {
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
        PlanCmd::Reapply {
            plan,
            previous,
            actor,
            out,
        } => {
            let mut p = pack::Plan::load(&plan)?;
            let old = pack::Plan::load(&previous)?;
            p.reapply(&old, &actor)?;
            save(&p, &out)
        }
    }
}

pub fn package(cmd: PackageCmd, settings: &Settings) -> Result<Response> {
    let store = &settings.store;
    match cmd {
        PackageCmd::Plan { series, out } => save(&settings.series_plan(&series)?, &out),
        PackageCmd::Portable {
            root,
            app_id,
            version,
            authorized,
            out,
        } => {
            if out.try_exists()? {
                return Err(Failure::input("output file exists"));
            }
            let plan = pack::portable(&root, store, &app_id, &version, authorized)?;
            save(&plan, &out)
        }
        PackageCmd::Export {
            plan,
            format,
            out,
            executable,
        } => {
            let plan = pack::Plan::load(&plan)?;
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
            let result = pack::build(&plan, store, &out, &backend)?;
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
        PackageCmd::Inspect { msi } => Response::document(pack::inspect(&msi)?),
        PackageCmd::Transform {
            msi,
            property,
            value,
            out,
        } => Response::document(pack::transform(&msi, &out, &property, &value)?),
        PackageCmd::Intune { msi, out } => Response::document(pack::export_intune(&msi, &out)?),
    }
}
