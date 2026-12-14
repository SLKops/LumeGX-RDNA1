//! A shadow may be referenced by thousands of slots. Only slot changes
//! need tree lookups. The per-frame pass normally reads two cached words.
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Ranges {
    starts: BTreeMap<u64, u32>,
    ends: BTreeMap<u64, u32>,
    pub(super) bounds: (u64, u64),
}

impl Ranges {
    pub(super) fn insert(&mut self, from: u64, to: u64) {
        self.bounds = if self.starts.is_empty() {
            (from, to)
        } else {
            (self.bounds.0.min(from), self.bounds.1.max(to))
        };
        *self.starts.entry(from).or_default() += 1;
        *self.ends.entry(to).or_default() += 1;
    }

    /// True if this was the last slot, in which case the span goes away.
    pub(super) fn remove(&mut self, from: u64, to: u64) -> bool {
        for (ends, at) in [(&mut self.starts, from), (&mut self.ends, to)] {
            let n = ends.get_mut(&at).expect("slot was registered with its shadow");
            *n -= 1;
            if *n == 0 {
                ends.remove(&at);
            }
        }
        if self.starts.is_empty() {
            return true;
        }
        if self.bounds.0 == from || self.bounds.1 == to {
            self.bounds = self.read();
        }
        false
    }

    pub(super) fn read(&self) -> (u64, u64) {
        (*self.starts.first_key_value().unwrap().0, *self.ends.last_key_value().unwrap().0)
    }
}

#[test]
fn bounds_match_full_scan_after_rebinding_and_duplicate_endpoints() {
    let mut ranges = Ranges::default();
    let mut slots = [None; 97];
    for i in 0..4000 {
        let k = (i * 31) % slots.len();
        if let Some((a, b)) = slots[k].take() {
            assert_eq!(ranges.remove(a, b), slots.iter().all(Option::is_none));
        }
        let a = (i % 13) as u64 * 32;
        let b = a + (1 + i % 5) as u64 * 32;
        slots[k] = Some((a, b));
        ranges.insert(a, b);
        let low = slots.iter().flatten().map(|v| v.0).min().unwrap();
        let high = slots.iter().flatten().map(|v| v.1).max().unwrap();
        assert_eq!(ranges.bounds, (low, high));
    }
    for (i, (a, b)) in slots.into_iter().flatten().enumerate() {
        assert_eq!(ranges.remove(a, b), i + 1 == slots.len());
    }
    ranges.insert(123, 456);
    assert_eq!(ranges.bounds, (123, 456));
}
