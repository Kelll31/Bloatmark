use super::*;

const CONTROLS: [(f64, &str); 5] = [
    (
        32.0,
        include_str!("../../../assets/motion/frames/32MiB.svg"),
    ),
    (
        128.0,
        include_str!("../../../assets/motion/frames/128MiB.svg"),
    ),
    (
        512.0,
        include_str!("../../../assets/motion/frames/512MiB.svg"),
    ),
    (
        2048.0,
        include_str!("../../../assets/motion/frames/2048MiB.svg"),
    ),
    (
        8192.0,
        include_str!("../../../assets/motion/frames/8192MiB.svg"),
    ),
];

fn body(svg: &str) -> &str {
    let first = svg.find("<g transform=").unwrap();
    &svg[first..svg.rfind("</svg>").unwrap()]
}

#[test]
fn approved_frames_include_every_path_and_control_point() {
    for (index, (value, reference)) in CONTROLS.into_iter().enumerate() {
        let target = reference.trim().replace("\r\n", "\n");
        let actual = frame(Some(value), 123.0, true);
        assert_eq!(level(Some(value)), Some(index as f32 * 0.25));
        assert_eq!(actual, frame(Some(value), 0.0, false));
        assert_eq!(body(&icon(Some(value))), body(&actual));
        if target != actual {
            let mismatch = target
                .bytes()
                .zip(actual.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(actual.len().min(target.len()));
            let near = |text: &str| {
                text.chars()
                    .skip(mismatch.saturating_sub(14))
                    .take(58)
                    .collect::<String>()
            };
            panic!(
                "{value} MiB diverges at {mismatch}. Expected '{}' but got '{}'",
                near(&target),
                near(&actual)
            );
        }
    }
    let brand = include_str!("../../../assets/brand/fugu.svg").replace("\r\n", "\n");
    assert_eq!(body(&brand), body(&frame(Some(512.0), 0.0, true)));
}

#[test]
fn memory_units_and_saturated_boundaries_keep_real_readings() {
    assert_eq!(mib(None), None);
    assert_eq!(mib(Some(1_048_577)), Some(1.0 + 1.0 / 1_048_576.0));
    for input in [
        None,
        Some(-1.0),
        Some(f64::NAN),
        Some(f64::INFINITY),
        Some(f64::NEG_INFINITY),
    ] {
        assert_eq!(level(input), None);
        assert!(frame(input, 0.1, false).is_empty());
        assert!(icon(input).is_empty());
    }
    assert_eq!(level(Some(-0.0)), Some(0.0));
    assert_eq!(level(Some(f64::MIN_POSITIVE)), Some(0.0));
    assert_eq!(level(Some(f64::MAX)), Some(1.0));
    let zero = frame(Some(0.0), 0.0, true);
    assert!(zero.contains(r#"aria-label="0 MiB""#));
    assert_eq!(body(&zero), body(CONTROLS[0].1));
    let high = frame(Some(16384.0), 0.0, true);
    assert!(high.contains(r#"aria-label="16384 MiB""#));
    assert_eq!(body(&high), body(CONTROLS[4].1));
}

#[test]
fn token_contract() {
    let tokens = include_str!("../../../design/tokens.json")
        .split_whitespace()
        .collect::<String>();
    for expected in [
        format!(r#""ink":"{INK}""#),
        format!(r#""sun":"{SUN}""#),
        format!(r#""changeMs":{CHANGE_MS}"#),
        format!(r#""swimMs":{SWIM_MS}"#),
        format!(r#""bubblesMs":{BUBBLES_MS}"#),
        format!(r#""minMiB":{MIN_MIB}"#),
        format!(r#""maxMiB":{MAX_MIB}"#),
    ] {
        assert!(tokens.contains(&expected), "token drift {expected}");
    }
}

#[test]
fn interruptible_cosine_changes_stop_after_480ms() {
    let mut change = Transition::new(Some(32.0));
    assert!(!change.is_active(0.0));
    assert!(change.set(Some(8192.0), 0.0, false));
    assert!(change.is_active(0.0));
    assert_eq!(change.level_at(0.0, false), Some(0.0));
    assert_eq!(change.level_at(0.24, false), Some(0.5));
    assert!(change.frame(0.24, false).contains("8192 MiB"));
    assert!(!change.set(Some(8192.0), 0.24, false));
    assert!(change.set(Some(32.0), 0.24, false));
    assert_eq!(change.level_at(0.24, false), Some(0.5));
    assert!((change.level_at(0.48, false).unwrap() - 0.25).abs() < 1e-6);
    assert_eq!(change.level_at(0.72, false), Some(0.0));
    assert!(!change.is_active(0.72));
    assert!(change.set(Some(512.0), 1.0, true));
    assert!(!change.is_active(1.0));
    assert_eq!(change.level_at(1.0, false), Some(0.5));
    change.set(Some(2048.0), 2.0, false);
    change.finish();
    assert_eq!(change.level_at(2.0, false), Some(0.75));
    change.set(None, 3.0, false);
    assert!(change.frame(3.0, false).is_empty());
    change.set(Some(0.0), 4.0, false);
    assert!(!change.is_active(4.0));
    assert_eq!(change.level_at(4.0, false), Some(0.0));
}

#[test]
fn motion_and_shape_events_are_independent() {
    let fish = frame(Some(512.0), 0.0, true);
    assert_eq!(fish, frame(Some(512.0), f32::NAN, false));
    assert_eq!(fish, frame(Some(512.0), 100.0, true));
    let live = frame(Some(512.0), std::f32::consts::FRAC_PI_2 / 1.6, false);
    assert_ne!(fish, live);
    assert!(live.contains(r#"rx="9" ry="0.36"#));
    assert_eq!(fish.matches(" rotate(").count(), 6);
    assert!(frame(Some(8192.0), 0.0, true).contains("scale(1)"));
    assert_eq!(drift(0.0, false).swim_y, 3.0);
    assert!((drift(2.1, false).swim_y + 5.0).abs() < 1e-5);
    assert!((drift(4.2, false).swim_y - 3.0).abs() < 1e-5);
    assert!((drift(1.6, false).bubble_opacity - 1.0).abs() < 1e-5);
    assert!((drift(3.2, false).bubble_y - 3.0).abs() < 1e-5);
    assert_eq!(drift(73.0, true), drift(0.0, true));
}

#[test]
fn cache_skips_repeated_idle_ticks_reduced_motion_and_completed_changes() {
    let mut cache = FrameCache::<String>::default();
    let value = Some(512.0);
    assert!(cache.frame(value, 0.0, false, |s| s).is_some());
    assert!(cache.frame(value, 0.01, false, |_| panic!()).is_some());
    assert!(cache.frame(value, 120.0, true, |_| panic!()).is_some());
    assert!(cache.icon(value, |s| s).is_some());
    assert!(cache.icon(value, |_| panic!()).is_some());
    assert!(cache.icon(None, |_| panic!()).is_none());
    let mut change = Transition::new(value);
    change.set(Some(128.0), 0.0, false);
    let rendered = cache.transition(&change, 0.48, false, |s| s).unwrap();
    assert_eq!(*rendered, frame(Some(128.0), 0.0, true));
    assert!(
        cache
            .transition(&change, 1.0, false, |_| panic!())
            .is_some()
    );
}

#[test]
fn standalone_loop_has_one_clock_and_a_stationary_fallback() {
    let svg = demo_svg();
    assert_eq!(svg.matches("<animateTransform ").count(), 1);
    assert_eq!(svg.matches("<ellipse rx=").count(), 97);
    assert_eq!(svg.matches("<ellipse cx=").count(), 97);
    assert!(svg.contains("prefers-reduced-motion:no-preference"));
    assert!(svg.contains(r#"dur="8s""#));
    assert!(!svg.contains("<script"));
    assert!(!svg.contains("href="));
    assert!(svg.contains(body(&frame(Some(512.0), 0.0, true))));
}
