use super::*;

#[test]
fn matching_windows_and_fixed_modes() {
    for n in 0..18 {
        assert_eq!(active(Mode::Alternate, n), n % 6 >= 3);
        assert!(active(Mode::On, n));
        assert!(!active(Mode::Off, n));
    }
}

#[test]
fn lookups_match_linear_search_across_growth_and_failed_inserts() {
    let mut index = Index::default();
    let mut seen = Vec::new();
    for i in 0..4000usize {
        let key = (i * 19) % 257;
        let pos = index.find(&seen, key, |&k| k);
        assert_eq!(pos, seen.iter().position(|&k| k == key));
        if pos.is_none() && i % 4 != 0 {
            seen.push(key);
        }
    }
    assert_eq!(seen.len(), 257);
}
