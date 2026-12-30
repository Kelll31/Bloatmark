use super::*;
use iced::advanced::{mouse, renderer};
use iced_runtime::user_interface::{Cache, UserInterface};
use iced_tiny_skia::graphics::{self, Viewport};

#[test]
fn start_requires_two_separate_actions_after_preflight() {
    let mut app = App::new(Lang::Ru);
    assert!(!app.may_start());
    let _ = app.update(Message::Agree(true));
    let _ = app.update(Message::Start);
    assert_eq!(app.stage, Stage::Checking);
    assert!(!app.accepted);
    let _ = app.update(Message::Checked(Err(Issue::Invalid)));
    let _ = app.update(Message::Agree(true));
    let _ = app.update(Message::Start);
    assert_eq!(app.stage, Stage::Blocked);
    assert!(!app.accepted);
    app.stage = Stage::Running;
    app.accepted = true;
    let _ = app.update(Message::Done(Err(Issue::Cancelled)));
    assert_eq!(app.stage, Stage::Ready);
    assert!(!app.accepted);
    assert!(!app.may_start());
}
fn load_fonts() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let mut f = graphics::text::font_system().write().unwrap();
        for bytes in ui::FONTS {
            f.load_font(bytes.into())
        }
    });
}
fn click(app: &App, x: f32, y: f32) -> Vec<Message> {
    let mut r = iced_tiny_skia::Renderer::new(ui::INTER, ui::BODY.into());
    let mut tree = UserInterface::build(app.view(), app.size, Cache::new(), &mut r);
    let point = iced::Point::new(x, y);
    let mut out = vec![];
    let _ = tree.update(
        &[
            Event::Window(window::Event::RedrawRequested(iced::time::Instant::now())),
            Event::Mouse(mouse::Event::CursorMoved { position: point }),
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ],
        mouse::Cursor::Available(point),
        &mut r,
        &mut iced_tiny_skia::core::clipboard::Null,
        &mut out,
    );
    out
}
#[test]
fn actual_widgets_require_explicit_consent_then_start() {
    load_fonts();
    for lang in [Lang::En, Lang::Ru, Lang::Es] {
        for (w, h) in [(1110., 660.), (960., 540.), (1366., 768.)] {
            let mut app = App::new(lang);
            app.resize(Size::new(w, h));
            let x = (app.size.width - 1290.).max(0.) / 2.;
            let y = app.size.height - (app.size.height - 740.).max(0.) / 2. - 32.;
            let right = app.size.width - x - 69.;
            assert!(click(&app, x + 32., y).is_empty());
            assert!(click(&app, right, y).is_empty());
            let _ = app.update(Message::Checked(Ok(control::inert_preview_run())));
            assert!(click(&app, right, y).is_empty());
            assert!(
                matches!(click(&app, x + 32., y).as_slice(), [Message::Agree(true)]),
                "{lang} {w} {h}"
            );
            let _ = app.update(Message::Agree(true));
            // Inspect the event only. The test never executes a start request.
            assert!(
                matches!(click(&app, right, y).as_slice(), [Message::Start]),
                "{lang} {w} {h}"
            );
            assert!(matches!(
                click(&app, x + 32., y).as_slice(),
                [Message::Agree(false)]
            ));
            let _ = app.update(Message::Agree(false));
            assert!(click(&app, right, y).is_empty());
        }
    }
}
#[test]
fn real_tree_renders_on_landscape_displays() {
    load_fonts();
    let active = if std::env::var_os("BLOATMARK_LAUNCHER_RECONNECT").is_some() {
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap();
        Some(control::recent_in(repo).expect("current run input binding"))
    } else {
        None
    };
    for mode in ["ready", "observed"] {
        if mode == "observed" && active.is_none() {
            continue;
        }
        for lang in [Lang::Ru, Lang::En, Lang::Es] {
            for (w, h) in [(1110, 660), (960, 540), (1440, 810)] {
                let mut app = App::new(lang);
                app.run = active.clone();
                if mode == "observed" {
                    app.stage = Stage::Inspecting;
                    app.refresh();
                    assert!(!app.may_start());
                } else {
                    app.stage = Stage::Ready;
                }
                app.resize(Size::new(w as f32, h as f32));
                let vp = Viewport::with_physical_size(Size::new(w, h), app.zoom);
                let bounds = vp.logical_size();
                let p = app.ui().p;
                let mut renderer = iced_tiny_skia::Renderer::new(ui::INTER, ui::BODY.into());
                let mut tree =
                    UserInterface::build(app.view(), bounds, Cache::new(), &mut renderer);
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
                    &app.ui().theme(),
                    &renderer::Style { text_color: p.text },
                    mouse::Cursor::Unavailable,
                );
                // iced 0.14's offscreen screenshot multiplies physical damage by
                // the scale a second time below 100%. Match its window compositor.
                let mut canvas = tiny_skia::Pixmap::new(w, h).unwrap();
                let mut mask = tiny_skia::Mask::new(w, h).unwrap();
                renderer.draw(
                    &mut canvas.as_mut(),
                    &mut mask,
                    &vp,
                    &[iced::Rectangle::with_size(bounds)],
                    p.bg,
                );
                let mut bytes = canvas.take();
                for pixel in bytes.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
                let image = image::RgbaImage::from_raw(w, h, bytes).unwrap();
                assert!(
                    image.pixels().all(|px| px.0[3] == 255),
                    "incomplete surface"
                );
                assert!(
                    image
                        .enumerate_pixels()
                        .filter(|(x, y, p)| *x > w * 7 / 10 && *y > h * 85 / 100 && p.0[1] > 100)
                        .count()
                        > 35,
                    "bottom action is clipped"
                );
                assert!(image.pixels().filter(|x| x.0[1] > 116).count() > 1800);
                if let Some(dir) = std::env::var_os("BLOATMARK_LAUNCHER_PREVIEW") {
                    image
                        .save(
                            std::path::Path::new(&dir)
                                .join(format!("launcher-{mode}-{}-{w}.png", lang.code())),
                        )
                        .unwrap();
                }
            }
        }
    }
}
