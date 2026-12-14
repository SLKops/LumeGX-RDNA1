use super::*;
use crate::settings::{BLOCK_SIZE, SETTINGS, put};

fn option(base: f64) -> Opt {
    Opt {
        def: SETTINGS.iter().find(|o| o.key == KEY).unwrap(),
        title: Some(base),
        wanted: None,
        running: None,
        queued: None,
        env: None,
    }
}

#[test]
fn cycles_restore_the_exact_default_and_require_confirmation() {
    for (base, high) in [(0.0, 2.0), (0.375, 2.0), (2.0, 4.0)] {
        let mut o = option(base);
        let mut t = Trial::default();
        let mut current = base;
        for n in 0..13 {
            let raised = n % 6 >= 3;
            if let Some(pick) = t.observe(&o, current, false) {
                assert!(n > 0 && n % 3 == 0);
                o.running = pick;
                current = o.written().unwrap_or(base);
            }
            assert_eq!(current, if raised { high } else { base });
            assert_eq!(o.wanted, None);
            assert_eq!(t.observe(&o, current, false), None);
            assert_eq!(t.valid(), n % 3 != 0);
            t.advance();
        }
    }
}

#[test]
fn missing_ticks_rejected_setting_and_menu_override_are_not_measurements() {
    let mut t = Trial {
        index: 3,
        ..Default::default()
    };
    let mut o = option(1.0);
    o.running = t.observe(&o, 1.0, false).unwrap();
    t.advance();
    assert!(!t.valid());
    assert_eq!(t.observe(&o, 1.0, false), None);
    assert!(!t.valid());
    assert_eq!(t.observe(&o, 2.0, false), None);
    assert!(!t.valid());
    t.advance();
    o.queued = Some(None);
    assert_eq!(t.observe(&o, 2.0, false), None);
    assert!(t.stopped && !t.valid());
}

#[test]
fn respects_user_choices_and_rejects_unusable_baselines() {
    for base in [4.0, 40.0, -1.0, f64::NAN] {
        let mut t = Trial::default();
        assert_eq!(t.observe(&option(base), base, false), None);
        assert!(!t.valid());
    }
    let mut o = option(0.0);
    let mut t = Trial {
        index: 3,
        ..Default::default()
    };
    o.wanted = Some(1);
    assert_eq!(t.observe(&o, 0.0, false), None);
    assert!(t.stopped);
    let mut t = Trial {
        index: 3,
        ..Default::default()
    };
    o.wanted = None;
    o.running = t.observe(&o, 0.0, false).unwrap();
    assert_eq!(t.observe(&o, 2.0, true), Some(None));
    assert!(t.stopped);
}

#[test]
fn changing_the_threshold_preserves_object_and_grass_lod() {
    let mut block = vec![0u128; BLOCK_SIZE.div_ceil(16)];
    let ptr = block.as_mut_ptr().cast::<u8>();
    let mut o = option(0.5);
    let mut t = Trial {
        index: 3,
        ..Default::default()
    };
    let lod = SETTINGS
        .iter()
        .find(|o| o.key == "lod_scale")
        .unwrap()
        .target;
    let grass = SETTINGS
        .iter()
        .find(|o| o.key == "grass_lod")
        .unwrap()
        .target;
    // SAFETY: a local, aligned block of the declared size.
    unsafe {
        put(ptr, lod, 0.5);
        put(ptr, grass, 1.0);
        o.running = t.observe(&o, 0.5, false).unwrap();
        put(ptr, o.def.target, o.written().unwrap());
        assert_eq!(get(ptr, o.def.target), Some(2.0));
        assert_eq!(get(ptr, lod), Some(0.5));
        assert_eq!(get(ptr, grass), Some(1.0));
    }
}
