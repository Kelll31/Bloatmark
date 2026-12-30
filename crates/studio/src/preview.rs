//! Deterministic offscreen rendering. Builds the actual iced widget tree.
//! No window, VM, clipboard, preference access or service is required.
use crate::{App, Boot, Route, ui};
use bloatmark_i18n::Lang;
use iced::{
    Renderer, Size,
    advanced::{mouse, renderer},
};
use iced_runtime::user_interface::{Cache, UserInterface};
use iced_tiny_skia::graphics::{self, Viewport};
use std::sync::Once;

#[derive(Clone, Debug)]
pub struct Frame<'a> {
    pub route: Route,
    pub lang: Lang,
    pub dark: bool,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub variant: &'a str,
}

impl Frame<'_> {
    pub fn effective_scale(&self) -> f32 {
        self.scale
            * ui::fit_scale(
                self.width as f32 / self.scale,
                self.height as f32 / self.scale,
            )
    }
}

pub fn route(name: &str) -> Result<Route, String> {
    Ok(match name.to_lowercase().as_str() {
        "index" => Route::Index,
        "report" => Route::Report,
        "compare" => Route::Compare,
        "lab" => Route::Lab,
        "studio" => Route::Studio,
        "components" => Route::Components,
        "settings" => Route::Settings,
        "about" => Route::About,
        "contribute" => Route::Contribute,
        "history" => Route::History,
        "diagnostics" => Route::Diagnostics,
        "methodology" => Route::Methodology,
        _ => return Err(format!("unknown screen {name}")),
    })
}

fn fonts() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let mut fonts = graphics::text::font_system().write().expect("font system");
        for font in ui::FONTS {
            fonts.load_font(font.into());
        }
    });
}
fn app(frame: &Frame<'_>, logical: Size) -> App {
    // Show the file picker control in previews of the main binary. The renderer
    // must not read any user-supplied path, even when exercising interactions.
    let mut app = App::new(Boot::catalog(
        vec![],
        frame.lang,
        Some(|_| Err("read-only preview".into())),
    ));
    app.frozen = true;
    app.size = Size::new(
        logical.width,
        ui::desk_height(logical.width, logical.height),
    );
    app.system_dark = frame.dark;
    app.route = frame.route;
    match frame.variant {
        "menu" => app.dialog = Some(crate::Dialog::Menu),
        "languages" => app.dialog = Some(crate::Dialog::Languages),
        "discard" => app.dialog = Some(crate::Dialog::Discard),
        "busy" => app.dialog = Some(crate::Dialog::Busy),
        _ => {}
    }
    match app.route {
        r if r.catalog() => {
            // These two phase previews require data outside the 7-Zip study.
            if frame.variant == "cedar"
                || (r == Route::Report && matches!(frame.variant, "closed" | "uninstall"))
            {
                app.browser.open_demo();
            } else if frame.variant != "empty" {
                app.browser.open_pilot();
            }
            app.browser.open_route(r);
            app.browser.preview(frame.variant);
        }
        Route::Studio => app.editor.preview(frame.variant),
        Route::Lab => app.lab.preview(frame.variant),
        Route::Diagnostics => app.lab.preview("diagnostics"),
        _ => {}
    }
    app
}
pub(crate) fn software_renderer() -> Renderer {
    fonts();
    let software = iced_tiny_skia::Renderer::new(ui::INTER, ui::BODY.into());
    #[cfg(feature = "gpu")]
    {
        Renderer::Secondary(software)
    }
    #[cfg(not(feature = "gpu"))]
    {
        software
    }
}
pub fn render(frame: &Frame<'_>) -> Result<image::RgbaImage, String> {
    let (w, h) = (frame.width, frame.height);
    if w < 960
        || h < 540
        || w <= h
        || w > 8192
        || h > 8192
        || u64::from(w) * u64::from(h) > 32_000_000
        || !(0.75..=4.0).contains(&frame.scale)
    {
        return Err(
            "expected a landscape desktop (at least 960 × 540 physical pixels) and a valid scale"
                .into(),
        );
    }
    let viewport = Viewport::with_physical_size(Size::new(w, h), frame.effective_scale());
    let bounds = viewport.logical_size();
    let app = app(frame, bounds);
    let p = app.ui().p;
    let mut renderer = software_renderer();
    let mut tree = UserInterface::build(app.view(), bounds, Cache::new(), &mut renderer);
    // The first redraw computes the enabled state of every interactive control.
    let _ = tree.update(
        &[iced::Event::Window(iced::window::Event::RedrawRequested(
            iced::time::Instant::now(),
        ))],
        mouse::Cursor::Unavailable,
        &mut renderer,
        &mut iced_tiny_skia::core::clipboard::Null,
        &mut Vec::new(),
    );
    tree.draw(
        &mut renderer,
        &app.theme(),
        &renderer::Style { text_color: p.text },
        mouse::Cursor::Unavailable,
    );
    #[cfg(feature = "gpu")]
    let Renderer::Secondary(mut skia) = renderer else {
        unreachable!()
    };
    #[cfg(not(feature = "gpu"))]
    let mut skia = renderer;
    // Iced's compositor owns the conversion from its native BGRA framebuffer to RGBA.
    let rgba = iced_tiny_skia::window::compositor::screenshot(&mut skia, &viewport, p.bg);
    image::RgbaImage::from_raw(w, h, rgba).ok_or_else(|| "unexpected RGBA buffer".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Dialog, Message};
    use iced::{
        Event, Point,
        keyboard::{Key, Modifiers, key::Named},
    };

    fn test_frame() -> Frame<'static> {
        Frame {
            route: Route::Index,
            lang: Lang::Ru,
            dark: true,
            width: 1440,
            height: 900,
            scale: 1.,
            variant: "",
        }
    }

    fn click(app: &App, x: f32, y: f32) -> Vec<Message> {
        let mut renderer = software_renderer();
        let mut tree = UserInterface::build(app.view(), app.size, Cache::new(), &mut renderer);
        let point = Point::new(x, y);
        let mut output = vec![];
        let events = [
            Event::Window(iced::window::Event::RedrawRequested(
                iced::time::Instant::now(),
            )),
            Event::Mouse(mouse::Event::CursorMoved { position: point }),
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ];
        let _ = tree.update(
            &events,
            mouse::Cursor::Available(point),
            &mut renderer,
            &mut iced_tiny_skia::core::clipboard::Null,
            &mut output,
        );
        output
    }
    fn named(app: &mut App, key: Named) {
        let _ = app.update(Message::Key(Key::Named(key), Modifiers::default()));
    }

    #[test]
    fn header_hits_and_dialog_backdrop_do_not_click_through() {
        let mut shell = app(&test_frame(), Size::new(1440., 900.));
        for (x, r) in [
            (240., Route::Index),
            (350., Route::Compare),
            (472., Route::Lab),
            (620., Route::Studio),
        ] {
            let messages = click(&shell, x, 24.);
            assert!(
                messages.iter().any(|m| matches!(m,Message::Go(t) if *t==r)),
                "{x} {r:?}: {messages:?}"
            );
        }
        let menu = click(&shell, 1400., 25.);
        assert!(
            menu.iter()
                .any(|m| matches!(m, Message::Modal(Some(Dialog::Menu))))
        );
        let _ = shell.update(Message::Modal(Some(Dialog::Menu)));
        let behind = click(&shell, 620., 24.);
        assert!(
            behind.iter().all(|m| !matches!(m, Message::Go(_))),
            "{behind:?}"
        );
        assert!(behind.iter().any(|m| matches!(m, Message::Modal(None))));
    }

    #[test]
    fn about_copies_the_complete_project_license_in_every_language() {
        let license = include_str!("../../../LICENSE");
        for &lang in Lang::all() {
            for dark in [true, false] {
                let frame = Frame {
                    route: Route::About,
                    lang,
                    dark,
                    ..test_frame()
                };
                let shell = app(&frame, Size::new(1440., 900.));
                let messages = click(&shell, 1340., 404.);
                assert!(
                    matches!(messages.as_slice(), [Message::Copy(body)] if body == license),
                    "license button in {lang}, dark={dark}: {messages:?}"
                );
            }
        }
    }

    #[test]
    fn contribution_guide_returns_to_both_entry_points_in_every_language() {
        for &lang in Lang::all() {
            for route in [Route::Index, Route::Studio] {
                let frame = Frame {
                    lang,
                    route,
                    ..test_frame()
                };
                let mut shell = app(&frame, Size::new(1440., 900.));
                assert_eq!(shell.route, route);
                named(&mut shell, Named::F1);
                assert_eq!(shell.route, Route::Contribute);
                named(&mut shell, Named::F1);
                assert_eq!(shell.route, route);
                assert_eq!(shell.lang, lang);
            }
        }
    }

    #[test]
    fn tools_and_language_can_be_changed_with_only_the_keyboard() {
        let mut shell = app(&test_frame(), Size::new(1440., 900.));
        let _ = shell.update(Message::Key(Key::Character("m".into()), Modifiers::ALT));
        assert_eq!(shell.dialog, Some(Dialog::Menu));
        named(&mut shell, Named::ArrowUp);
        named(&mut shell, Named::Enter);
        assert_eq!(shell.route, Route::About);
        named(&mut shell, Named::Escape);
        assert_eq!(shell.route, Route::Index);
        let _ = shell.update(Message::Key(Key::Character("l".into()), Modifiers::ALT));
        assert_eq!(shell.dialog, Some(Dialog::Languages));
        let language = Lang::all()[(shell.dialog_focus + 1) % Lang::all().len()];
        named(&mut shell, Named::Tab);
        named(&mut shell, Named::Enter);
        assert_eq!(shell.lang, language);
        let _ = shell.update(Message::CycleTheme);
        assert!(!shell.dark());
        let _ = shell.update(Message::Motion(true));
        shell.frozen = false;
        assert!(shell.ui().reduced_motion);
        shell.frozen = true;
        let _ = shell.update(Message::Modal(Some(Dialog::Discard)));
        named(&mut shell, Named::Enter);
        assert!(shell.dialog.is_none());
    }

    #[test]
    fn high_dpi_resize_never_accumulates_and_portrait_never_restacks() {
        let mut shell = app(&test_frame(), Size::new(1440., 900.));
        shell.resize(Size::new(683., 384.));
        let zoom = shell.zoom;
        for _ in 0..15 {
            shell.resize(Size::new(683. / shell.zoom, 384. / shell.zoom));
            assert!((shell.size.height - ui::MIN_HEIGHT).abs() < 0.1);
            assert!(shell.size.width >= ui::MIN_WIDTH);
            assert!((shell.zoom - zoom).abs() < 0.0001);
        }
        shell.resize(Size::new(820. / shell.zoom, 1120. / shell.zoom));
        assert!(shell.size.width > shell.size.height);
        shell.resize(Size::new(1440. / shell.zoom, 900. / shell.zoom));
        assert_eq!(shell.zoom, 1.);
        assert!((shell.size.width - 1440.).abs() < 0.01);
    }

    #[test]
    fn public_compare_and_the_lab_exercise_never_share_a_source() {
        let frame = Frame {
            route: Route::Compare,
            ..test_frame()
        };
        let size = Size::new(1440., 900.);
        let mut shell = app(&frame, size);
        let available = bloatmark_core::pilot::seven_zip().is_some();
        assert_eq!(shell.browser.is_pilot(), available);
        assert!(!shell.demo());
        let _ = shell.update(Message::Lab(crate::lab::Message::Report(false)));
        assert_eq!(shell.route, Route::Report);
        assert!(shell.demo() && !shell.browser.is_pilot());
        let _ = shell.update(Message::ComparePilot);
        assert_eq!(shell.browser.is_pilot(), available);
        assert_eq!(shell.demo(), !available);
        assert_eq!(
            shell.route,
            if available {
                Route::Compare
            } else {
                Route::Report
            }
        );
        let cedar = app(
            &Frame {
                variant: "cedar",
                ..frame
            },
            size,
        );
        assert!(cedar.demo() && !cedar.browser.is_pilot());
    }

    #[test]
    fn preview_only_phases_use_the_exercise_and_show_different_metrics() {
        let frame = Frame {
            route: Route::Report,
            ..test_frame()
        };
        let exercise = render(&Frame {
            variant: "cedar",
            ..frame.clone()
        })
        .unwrap();
        let views = ["closed", "uninstall"].map(|variant| {
            let phase = Frame {
                variant,
                ..frame.clone()
            };
            let shell = app(&phase, Size::new(1440., 900.));
            assert!(shell.demo() && !shell.browser.is_pilot());
            let view = render(&phase).unwrap();
            assert_ne!(view, exercise);
            view
        });
        assert_ne!(views[0], views[1]);
    }

    #[test]
    fn replay_cancellation_confirmation_and_report_route_are_independent() {
        let mut shell = app(&test_frame(), Size::new(1440., 900.));
        let _ = shell.go(Route::Lab, true);
        named(&mut shell, Named::Space);
        named(&mut shell, Named::Space);
        let future = std::time::Instant::now() + std::time::Duration::from_secs(8);
        let _ = shell.update(Message::Lab(crate::lab::Message::Tick(future)));
        assert_eq!(shell.route, Route::Lab);
        named(&mut shell, Named::Space);
        let _ = shell.update(Message::Lab(crate::lab::Message::Tick(future)));
        named(&mut shell, Named::Enter);
        assert_eq!(shell.route, Route::Report);
        assert!(shell.demo());
    }

    #[test]
    fn reproducible_render_uses_the_desktop_palette_and_real_text() {
        let frame = test_frame();
        let a = render(&frame).unwrap();
        let b = render(&frame).unwrap();
        assert_eq!(a, b);
        assert!(a.pixels().any(|p| p.0 == [16, 18, 22, 255]));
        let light = render(&Frame {
            dark: false,
            ..frame.clone()
        })
        .unwrap();
        assert_ne!(a, light);
        let en = render(&Frame {
            lang: Lang::En,
            ..frame
        })
        .unwrap();
        assert!(a.pixels().zip(en.pixels()).filter(|(p, q)| p != q).count() > 1500);
    }

    #[test]
    fn rejects_invalid_and_oversized_viewports() {
        for (width, height, scale) in [
            (0, 720, 1.),
            (u32::MAX, 900, 1.),
            (1080, 1920, 1.),
            (1024, 1024, 1.),
            (1440, 900, 0.),
            (1440, 900, f32::NAN),
        ] {
            assert!(
                render(&Frame {
                    route: Route::Index,
                    lang: Lang::En,
                    dark: true,
                    width,
                    height,
                    scale,
                    variant: ""
                })
                .is_err()
            );
        }
    }
}
