//! The only door to the system file dialogs. A scripted run answers them in
//! advance, because an offscreen page has no desktop to show them on.
use std::{cell::RefCell, collections::VecDeque, path::PathBuf};

#[derive(Default)]
struct Script {
    answers: VecDeque<Option<PathBuf>>,
    unanswered: usize,
}

thread_local! {
    static SCRIPT: RefCell<Option<Script>> = const { RefCell::new(None) };
}

/// While it lives, no dialog opens on this thread.
pub(crate) struct Scripted(());

impl Scripted {
    pub(crate) fn start() -> Self {
        SCRIPT.set(Some(Script::default()));
        Self(())
    }
    /// `None` stands for a cancelled dialog.
    pub(crate) fn answer(&self, path: Option<PathBuf>) {
        SCRIPT.with_borrow_mut(|script| {
            if let Some(script) = script {
                script.answers.push_back(path);
            }
        });
    }
    pub(crate) fn unused(&self) -> usize {
        SCRIPT.with_borrow(|script| script.as_ref().map_or(0, |s| s.answers.len()))
    }
    /// Dialogs that opened without an answer since the last call.
    pub(crate) fn take_unanswered(&self) -> usize {
        SCRIPT.with_borrow_mut(|script| {
            script
                .as_mut()
                .map_or(0, |s| std::mem::take(&mut s.unanswered))
        })
    }
}

impl Drop for Scripted {
    fn drop(&mut self) {
        SCRIPT.set(None);
    }
}

/// The outer `None` means that nobody scripts this thread.
fn scripted() -> Option<Option<PathBuf>> {
    SCRIPT.with_borrow_mut(|script| {
        let script = script.as_mut()?;
        Some(script.answers.pop_front().unwrap_or_else(|| {
            script.unanswered += 1;
            None
        }))
    })
}

pub(crate) fn file(dialog: rfd::FileDialog) -> Option<PathBuf> {
    scripted().unwrap_or_else(|| dialog.pick_file())
}

pub(crate) fn folder(dialog: rfd::FileDialog) -> Option<PathBuf> {
    scripted().unwrap_or_else(|| dialog.pick_folder())
}

pub(crate) fn save(dialog: rfd::FileDialog) -> Option<PathBuf> {
    scripted().unwrap_or_else(|| dialog.save_file())
}

pub(crate) async fn folder_async(title: &str) -> Option<PathBuf> {
    if let Some(answer) = scripted() {
        return answer;
    }
    let dialog = rfd::AsyncFileDialog::new().set_title(title);
    Some(dialog.pick_folder().await?.path().to_owned())
}
