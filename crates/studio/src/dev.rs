//! Developer mode: drives the real pages without a window. Pointer and
//! keyboard events pass through the same widgets, messages and background
//! jobs as in the application. System dialogs are answered by the script.
//! User preferences are neither read nor written.
mod find;
#[cfg(test)]
mod tests;

use crate::{
    App, Boot, Message, Route,
    picker::Scripted,
    preview::{self, Frame},
    ui,
};
use bloatmark_packaging::Stores;
use find::Page;
pub use find::{Item, Target};
use iced::{
    Event, Rectangle, Renderer, Size, Task,
    advanced::{clipboard, mouse, widget::operation::Outcome},
    event::Status,
    futures::{StreamExt, executor::block_on},
    keyboard::{self, Key, Modifiers, key},
    window,
};
use iced_runtime::{
    Action,
    user_interface::{Cache, UserInterface},
};
use iced_tiny_skia::graphics::Viewport;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Redraws after which a page must stop producing messages.
const SETTLE_LIMIT: usize = 32;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    /// Opens a page by its name in `gui-preview --list`.
    Open(String),
    Click(Target),
    /// Replaces the text of a field.
    Fill {
        field: Target,
        text: String,
    },
    /// For example `escape` or `ctrl+a`.
    Key(String),
    /// Positive lines move down.
    Scroll {
        over: Target,
        lines: f32,
    },
    /// Answers the next system dialog. `null` cancels it.
    Choose(Option<PathBuf>),
    /// Drops a file on the window.
    Drop(PathBuf),
    Expect(String),
    Absent(String),
    /// Saves a picture under this name.
    Shot(String),
}

pub struct Session {
    app: App,
    cache: Cache,
    renderer: Renderer,
    viewport: Viewport,
    cursor: mouse::Cursor,
    dialogs: Scripted,
    /// Relative answers start here.
    base: PathBuf,
    closed: bool,
}

impl Session {
    /// `store` receives the private copies of imported files.
    pub fn new(frame: &Frame<'_>, store: PathBuf, base: &Path) -> Result<Self, String> {
        let viewport = preview::viewport(frame)?;
        let mut boot = Boot::catalog(vec![], frame.lang, None);
        boot.route = frame.route;
        boot.stores = Stores::chosen(store);
        let mut app = App::new(boot);
        app.frozen = true;
        app.system_dark = frame.dark;
        let window = viewport.logical_size();
        app.size = Size::new(window.width, ui::desk_height(window.width, window.height));
        let mut session = Self {
            app,
            cache: Cache::new(),
            renderer: preview::software_renderer(),
            viewport,
            cursor: mouse::Cursor::Unavailable,
            dialogs: Scripted::start(),
            base: base.to_owned(),
            closed: false,
        };
        session.settle()?;
        Ok(session)
    }

    /// Runs one step and every background job it starts.
    pub fn step(&mut self, step: &Step) -> Result<(), String> {
        if self.closed {
            return Err("the application has been closed".into());
        }
        match step {
            Step::Open(name) => {
                let route: Route = preview::route(name)?;
                self.send(Message::Go(route));
            }
            Step::Click(target) => {
                let point = self.page().point(target)?;
                self.click(point)?;
            }
            Step::Fill { field, text } => self.fill(field, text)?,
            Step::Key(chord) => {
                let (key, modifiers) = chord_of(chord)?;
                self.press(key, None, modifiers);
            }
            Step::Scroll { over, lines } => {
                self.cursor = mouse::Cursor::Available(self.page().point(over)?);
                let delta = mouse::ScrollDelta::Lines { x: 0., y: -lines };
                self.pump(&[Event::Mouse(mouse::Event::WheelScrolled { delta })]);
            }
            Step::Choose(path) => self
                .dialogs
                .answer(path.as_ref().map(|p| self.base.join(p))),
            Step::Drop(path) => {
                let dropped = window::Event::FileDropped(self.base.join(path));
                self.send(Message::Window(dropped));
            }
            Step::Expect(text) if !self.page().shows(text) => {
                return Err(format!("\"{text}\" is not visible"));
            }
            Step::Absent(text) if self.page().shows(text) => {
                return Err(format!("\"{text}\" is visible"));
            }
            Step::Expect(_) | Step::Absent(_) | Step::Shot(_) => {}
        }
        self.settle()?;
        if self.dialogs.take_unanswered() > 0 {
            return Err("a system dialog opened, put \"choose\" before this step".into());
        }
        Ok(())
    }

    /// A script that prepared an answer expected a dialog.
    pub fn finish(&self) -> Result<(), String> {
        match self.dialogs.unused() {
            0 => Ok(()),
            n => Err(format!("{n} prepared answers were never asked for")),
        }
    }

    pub fn visible(&mut self) -> Vec<Item> {
        let mut items = self.page().items;
        items.retain(|i| i.at.is_some() && !i.text.trim().is_empty());
        items
    }

    pub fn shot(&mut self) -> Result<image::RgbaImage, String> {
        let cache = std::mem::take(&mut self.cache);
        let (image, cache) = preview::draw(
            &self.app,
            &self.viewport,
            &mut self.renderer,
            cache,
            self.cursor,
        )?;
        self.cache = cache;
        Ok(image)
    }

    fn page(&mut self) -> Page {
        let mut page = Page::new(Rectangle::with_size(self.app.size));
        self.operate(&mut page);
        page
    }

    fn operate(&mut self, operation: &mut dyn iced::advanced::widget::Operation) {
        let cache = std::mem::take(&mut self.cache);
        let mut tree =
            UserInterface::build(self.app.view(), self.app.size, cache, &mut self.renderer);
        tree.operate(&self.renderer, operation);
        self.cache = tree.into_cache();
    }

    /// Delivers events to the page, then the resulting messages to the
    /// application. Returns the number of messages and the last status.
    fn pump(&mut self, events: &[Event]) -> (usize, Status) {
        let redraw = window::Event::RedrawRequested(iced::time::Instant::now());
        let events: Vec<_> = std::iter::once(Event::Window(redraw))
            .chain(events.iter().cloned())
            .collect();
        let mut messages = vec![];
        let cache = std::mem::take(&mut self.cache);
        let mut tree =
            UserInterface::build(self.app.view(), self.app.size, cache, &mut self.renderer);
        let (_, statuses) = tree.update(
            &events,
            self.cursor,
            &mut self.renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        self.cache = tree.into_cache();
        let count = messages.len();
        for message in messages {
            self.send(message);
        }
        (count, statuses.last().copied().unwrap_or(Status::Ignored))
    }

    fn settle(&mut self) -> Result<(), String> {
        for _ in 0..SETTLE_LIMIT {
            if self.pump(&[]).0 == 0 {
                return Ok(());
            }
        }
        Err("the page keeps changing by itself".into())
    }

    fn send(&mut self, message: Message) {
        let task = self.app.update(message);
        self.run(task);
    }

    fn run(&mut self, task: Task<Message>) {
        let Some(mut actions) = iced_runtime::task::into_stream(task) else {
            return;
        };
        while let Some(action) = block_on(actions.next()) {
            match action {
                Action::Output(message) => self.send(message),
                Action::Widget(first) => {
                    let mut next = Some(first);
                    while let Some(mut operation) = next.take() {
                        self.operate(&mut operation);
                        if let Outcome::Chain(more) = operation.finish() {
                            next = Some(more);
                        }
                    }
                }
                Action::Exit => self.closed = true,
                // There is no window, system clipboard or display here.
                _ => {}
            }
        }
    }

    fn click(&mut self, point: iced::Point) -> Result<(), String> {
        let field = self.page().is_field(point);
        self.cursor = mouse::Cursor::Available(point);
        let (messages, _) = self.pump(&[
            Event::Mouse(mouse::Event::CursorMoved { position: point }),
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ]);
        if messages == 0 && !field {
            return Err(format!(
                "nothing reacts at {:.0}, {:.0}, the control may be disabled",
                point.x, point.y
            ));
        }
        Ok(())
    }

    fn fill(&mut self, field: &Target, text: &str) -> Result<(), String> {
        let point = self.page().field(field)?;
        self.click(point)?;
        self.press(Key::Character("a".into()), None, Modifiers::COMMAND);
        if text.is_empty() {
            self.press(Key::Named(key::Named::Backspace), None, Modifiers::empty());
        }
        for c in text.chars() {
            let typed = c.to_string();
            let key = match c {
                ' ' => Key::Named(key::Named::Space),
                _ => Key::Character(typed.as_str().into()),
            };
            self.press(key, Some(&typed), Modifiers::empty());
        }
        let now = self.page();
        let shown = now.items.iter().any(|i| i.input && i.text == text);
        if !text.is_empty() && !shown {
            return Err(format!("the field did not accept \"{text}\""));
        }
        Ok(())
    }

    /// As in the window, a key that no widget wants becomes a shortcut.
    fn press(&mut self, key: Key, text: Option<&str>, modifiers: Modifiers) {
        let changed = |m| Event::Keyboard(keyboard::Event::ModifiersChanged(m));
        let (_, status) = self.pump(&[
            changed(modifiers),
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key.clone(),
                physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                location: keyboard::Location::Standard,
                modifiers,
                text: text.map(Into::into),
                repeat: false,
            }),
        ]);
        if status == Status::Ignored {
            self.send(Message::Key(key, modifiers));
        }
        self.pump(&[changed(Modifiers::empty())]);
    }
}

fn chord_of(chord: &str) -> Result<(Key, Modifiers), String> {
    use key::Named as N;
    let mut parts: Vec<_> = chord.split('+').collect();
    let last = parts.pop().unwrap_or_default();
    let mut modifiers = Modifiers::empty();
    for part in parts {
        modifiers |= match part {
            "ctrl" => Modifiers::COMMAND,
            "shift" => Modifiers::SHIFT,
            "alt" => Modifiers::ALT,
            _ => return Err(format!("unknown modifier in \"{chord}\"")),
        };
    }
    let key = match last {
        "enter" => Key::Named(N::Enter),
        "escape" => Key::Named(N::Escape),
        "tab" => Key::Named(N::Tab),
        "space" => Key::Named(N::Space),
        "up" => Key::Named(N::ArrowUp),
        "down" => Key::Named(N::ArrowDown),
        "left" => Key::Named(N::ArrowLeft),
        "right" => Key::Named(N::ArrowRight),
        "home" => Key::Named(N::Home),
        "end" => Key::Named(N::End),
        "pageup" => Key::Named(N::PageUp),
        "pagedown" => Key::Named(N::PageDown),
        "f1" => Key::Named(N::F1),
        c if c.chars().count() == 1 => Key::Character(c.into()),
        _ => return Err(format!("unknown key in \"{chord}\"")),
    };
    Ok((key, modifiers))
}
