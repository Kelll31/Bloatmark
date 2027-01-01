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
        "msi" => Route::Msi,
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
pub(crate) fn viewport(frame: &Frame<'_>) -> Result<Viewport, String> {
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
    Ok(Viewport::with_physical_size(
        Size::new(w, h),
        frame.effective_scale(),
    ))
}
pub fn render(frame: &Frame<'_>) -> Result<image::RgbaImage, String> {
    let viewport = viewport(frame)?;
    let app = app(frame, viewport.logical_size());
    let mut renderer = software_renderer();
    let cursor = mouse::Cursor::Unavailable;
    draw(&app, &viewport, &mut renderer, Cache::new(), cursor).map(|(image, _)| image)
}
/// Draws the page and hands back the state of its widgets.
pub(crate) fn draw(
    app: &App,
    viewport: &Viewport,
    renderer: &mut Renderer,
    cache: Cache,
    cursor: mouse::Cursor,
) -> Result<(image::RgbaImage, Cache), String> {
    let p = app.ui().p;
    let mut tree = UserInterface::build(app.view(), viewport.logical_size(), cache, renderer);
    // The first redraw computes the enabled state of every interactive control.
    let _ = tree.update(
        &[iced::Event::Window(iced::window::Event::RedrawRequested(
            iced::time::Instant::now(),
        ))],
        cursor,
        renderer,
        &mut iced_tiny_skia::core::clipboard::Null,
        &mut Vec::new(),
    );
    tree.draw(
        renderer,
        &app.theme(),
        &renderer::Style { text_color: p.text },
        cursor,
    );
    let cache = tree.into_cache();
    #[cfg(feature = "gpu")]
    let Renderer::Secondary(skia) = renderer else {
        return Err("a software renderer is required".into());
    };
    #[cfg(not(feature = "gpu"))]
    let skia = renderer;
    // Iced's compositor owns the conversion from its native BGRA framebuffer to RGBA.
    let rgba = iced_tiny_skia::window::compositor::screenshot(skia, viewport, p.bg);
    let size = viewport.physical_size();
    let image = image::RgbaImage::from_raw(size.width, size.height, rgba)
        .ok_or("unexpected RGBA buffer")?;
    Ok((image, cache))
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
    /// Finds a control the way a person does: by looking for a spot on the
    /// drawn page that reacts to the pointer. Returns after one fresh click.
    fn press(app: &mut App, name: &str, wanted: impl Fn(&Message) -> bool) {
        const STEP: (u16, u16) = (18, 9);
        let hit = {
            let mut renderer = software_renderer();
            let mut tree = UserInterface::build(app.view(), app.size, Cache::new(), &mut renderer);
            let columns = (app.size.width / f32::from(STEP.0)) as u16;
            let rows = (app.size.height / f32::from(STEP.1)) as u16;
            (0..rows)
                .flat_map(|y| (0..columns).map(move |x| (x, y)))
                .map(|(x, y)| Point::new(f32::from(x * STEP.0), f32::from(y * STEP.1)))
                .find(|&position| {
                    let mut output = vec![];
                    let _ = tree.update(
                        &[
                            Event::Mouse(mouse::Event::CursorMoved { position }),
                            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                        ],
                        mouse::Cursor::Available(position),
                        &mut renderer,
                        &mut iced_tiny_skia::core::clipboard::Null,
                        &mut output,
                    );
                    output.iter().any(&wanted)
                })
        };
        let point = hit.unwrap_or_else(|| panic!("nothing on the page offers {name}"));
        let message = click(app, point.x, point.y)
            .into_iter()
            .find(|m| wanted(m))
            .unwrap_or_else(|| panic!("{name} did not react to a single click"));
        let _ = app.update(message);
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
    fn global_shortcuts_follow_key_positions_on_a_russian_layout() {
        let press = |shell: &mut App, c: &str, mods| {
            let _ = shell.update(Message::Key(Key::Character(c.into()), mods));
        };
        for (menu, languages, theme) in [("ь", "д", "е"), ("Ь", "Д", "Е"), ("M", "L", "T")] {
            let mut shell = app(&test_frame(), Size::new(1440., 900.));
            press(&mut shell, menu, Modifiers::ALT);
            assert_eq!(shell.dialog, Some(Dialog::Menu), "{menu}");
            named(&mut shell, Named::Escape);
            press(&mut shell, languages, Modifiers::ALT);
            assert_eq!(shell.dialog, Some(Dialog::Languages), "{languages}");
            named(&mut shell, Named::Escape);
            let dark = shell.dark();
            press(&mut shell, theme, Modifiers::ALT);
            assert_ne!(shell.dark(), dark, "{theme}");
            press(&mut shell, "б", Modifiers::COMMAND);
            assert_eq!(shell.route, Route::Settings);
        }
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

    /// The whole public route, by pointer only: open the measured pair, turn
    /// it around, narrow it, read a report, then change language and theme.
    #[test]
    fn seven_zip_journey_works_by_pointer_in_every_language_and_theme() {
        use crate::browser::Message as B;
        use bloatmark_core::Metric;
        if bloatmark_core::pilot::seven_zip().is_none() {
            return;
        }
        for (&lang, dark) in Lang::all().iter().zip([true, false, true]) {
            let empty = Frame {
                lang,
                dark,
                variant: "empty",
                ..test_frame()
            };
            let mut shell = app(&empty, Size::new(1440., 900.));
            assert!(!shell.demo() && !shell.browser.is_pilot());
            press(&mut shell, "the measured pair", |m| {
                matches!(m, Message::Browser(B::Workspace(_)) | Message::ComparePilot)
            });
            assert_eq!(shell.route, Route::Compare);
            assert!(shell.browser.is_pilot() && !shell.demo());

            let before = shell.browser.pair_versions();
            press(&mut shell, "swap", |m| {
                matches!(m, Message::Browser(B::Swap))
            });
            let after = shell.browser.pair_versions();
            assert_eq!(
                before.iter().rev().collect::<Vec<_>>(),
                after.iter().collect::<Vec<_>>()
            );
            press(&mut shell, "swap back", |m| {
                matches!(m, Message::Browser(B::Swap))
            });
            assert_eq!(shell.browser.pair_versions(), before);

            press(&mut shell, "launch details", |m| {
                matches!(m, Message::Browser(B::Detail(Metric::Launch)))
            });
            assert!(shell.page_modal());
            press(&mut shell, "close details", |m| {
                matches!(m, Message::Browser(B::Close))
            });
            assert!(!shell.page_modal());

            press(&mut shell, "a version report", |m| {
                matches!(m, Message::Browser(B::Report(_)))
            });
            assert_eq!(shell.route, Route::Report);
            assert!(shell.browser.is_pilot());
            press(&mut shell, "another metric", |m| {
                matches!(m, Message::Browser(B::SetMetric(_)))
            });
            press(&mut shell, "the comparison", |m| {
                matches!(
                    m,
                    Message::Browser(B::CompareCurrent) | Message::Go(Route::Compare)
                )
            });
            assert_eq!(shell.route, Route::Compare);

            press(&mut shell, "languages", |m| {
                matches!(m, Message::Modal(Some(Dialog::Languages)))
            });
            let next = *Lang::all().iter().find(|&&l| l != lang).expect("languages");
            press(
                &mut shell,
                "another language",
                |m| matches!(m, Message::Language(l) if *l == next),
            );
            assert_eq!(shell.lang, next);
            assert!(shell.browser.is_pilot(), "language keeps the measured pair");
            assert_eq!(shell.browser.pair_versions(), before);
            press(&mut shell, "theme", |m| matches!(m, Message::CycleTheme));
            assert_ne!(shell.dark(), dark);
            assert_eq!(shell.browser.pair_versions(), before);
        }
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
