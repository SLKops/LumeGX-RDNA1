/// The caption drains these counters each second. Weight by the number of
/// presents in each sample, so a slow second doesn't count as many frames
/// as a fast one. The enclosing meter measures elapsed time at present.
#[derive(Default)]
pub(super) struct Totals {
    frames: u64,
    sums: [f64; 9],
}

impl Totals {
    pub(super) fn add(&mut self, frames: u32, per_frame: [f64; 9]) {
        self.frames += u64::from(frames);
        for (total, value) in self.sums.iter_mut().zip(per_frame) {
            *total += value * f64::from(frames);
        }
    }

    pub(super) fn take(&mut self) -> (u64, [f64; 9]) {
        let Self { frames, sums } = std::mem::take(self);
        debug_assert!(frames > 0);
        (frames, sums.map(|sum| sum / frames as f64))
    }
}

#[test]
fn report_weights_by_presents_and_resets() {
    let mut report = Totals::default();
    for _ in 0..4 {
        report.add(20, [4500.0; 9]);
    }
    report.add(10, [9000.0; 9]);
    assert_eq!(report.take(), (90, [5000.0; 9]));
    report.add(12, [7.0; 9]);
    assert_eq!(report.take(), (12, [7.0; 9]));
}
