use super::*;

#[test]
fn runs_three_windows_per_mode_and_excludes_switches() {
    let trial = Mutex::new(Sample::default());
    for index in 0..12 {
        for _ in 0..5 {
            measure(&trial, true, |on| {
                assert_eq!(on, index % 6 < 3);
                true
            });
        }
        let old = trial.lock().unwrap().advance();
        assert_eq!(old.valid(), index % 3 != 0);
        assert_eq!(old.ticks, 5);
    }
}

#[test]
fn failed_off_is_never_counted_as_success_by_later_noops() {
    let trial = Mutex::new(Sample::default());
    measure(&trial, true, |_| true);
    trial.lock().unwrap().index = 3;
    measure(&trial, true, |_| false);
    for _ in 3..6 {
        measure(&trial, true, |_| true);
        assert!(!trial.lock().unwrap().advance().valid());
    }
    measure(&trial, true, |_| true);
    assert!(!trial.lock().unwrap().advance().valid());
    measure(&trial, true, |_| true);
    assert!(trial.lock().unwrap().advance().valid());
}

#[test]
fn missing_ticks_frame_generation_and_cross_window_updates() {
    let trial = Mutex::new(Sample::default());
    assert!(!trial.lock().unwrap().advance().valid());
    measure(&trial, false, |on| {
        assert!(!on);
        true
    });
    assert!(!trial.lock().unwrap().advance().valid());
    measure(&trial, true, |on| {
        assert!(on);
        trial.lock().unwrap().advance();
        true
    });
    let current = trial.lock().unwrap();
    assert_eq!(current.index, 3);
    assert_eq!(current.ticks, 0);
    assert!(current.invalid);
}
