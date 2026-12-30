//! The export carries only the public projection and statistics computed
//! from it. A folder picker avoids accidentally replacing an existing report.
use super::model::Collection;
use bloatmark_core::{Kind, Metric, projection::PublicSeries, summarize};
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};

pub(super) fn export(series: &PublicSeries, parent: &Path) -> Result<String, ()> {
    series.validate().map_err(|_| ())?;
    let id = series.id();
    let view = series.view();
    let metrics = Metric::for_kind(series.kind)
        .map(|key| {
            json!({
                "name":key,"unit":key.unit(),"phase":key.phase(),
                "summary":summarize(&view,key)
            })
        })
        .collect::<Vec<_>>();
    let origin = if series.kind == Kind::Synthetic {
        "DEMO"
    } else {
        "local"
    };
    let document = json!({"schema_version":1,"provenance":origin,"projection_id":id,
        "series":series,"metrics":metrics});
    let mut copy = tempfile::NamedTempFile::new_in(parent).map_err(|_| ())?;
    serde_json::to_writer_pretty(&mut copy, &document).map_err(|_| ())?;
    copy.write_all(b"\n").map_err(|_| ())?;
    copy.as_file().sync_all().map_err(|_| ())?;
    let stem = format!(
        "{origin}-{}-{}-{}",
        series.app_id,
        series.version,
        &id[..12]
    );
    for n in 0..1000 {
        let name = if n == 0 {
            format!("{stem}.json")
        } else {
            format!("{stem}-{n}.json")
        };
        match copy.persist_noclobber(parent.join(&name)) {
            Ok(_) => return Ok(name),
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                copy = error.file;
            }
            Err(_) => return Err(()),
        }
    }
    Err(())
}

pub(super) async fn save(series: PublicSeries, title: &'static str) -> Result<Option<String>, ()> {
    let Some(folder) = rfd::AsyncFileDialog::new()
        .set_title(title)
        .pick_folder()
        .await
    else {
        return Ok(None);
    };
    export(&series, folder.path()).map(Some)
}

pub(super) async fn load(
    path: Option<PathBuf>,
    loader: crate::IndexLoader,
    title: &'static str,
) -> Result<Option<Collection>, ()> {
    let path = match path {
        Some(path) => path,
        None => {
            let Some(folder) = rfd::AsyncFileDialog::new()
                .set_title(title)
                .pick_folder()
                .await
            else {
                return Ok(None);
            };
            folder.path().to_owned()
        }
    };
    let rows = loader(&path).map_err(|_| ())?;
    Collection::new(rows, Kind::Local).map(Some)
}
