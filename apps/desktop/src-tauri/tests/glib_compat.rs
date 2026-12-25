#![cfg(target_os = "linux")]

#[test]
fn variant_strings_iterate_in_both_directions() {
    use glib::{ToVariant, Variant};
    let values =
        Variant::array_from_iter::<String>(["α", "", "middle", "last"].map(|s| s.to_variant()));
    let mut iter = values.array_iter_str().unwrap();
    assert_eq!(iter.next(), Some("α"));
    assert_eq!(iter.next_back(), Some("last"));
    assert_eq!(iter.nth(1), Some("middle"));
    assert_eq!(iter.next(), None);
    assert_eq!(values.array_iter_str().unwrap().last(), Some("last"));
}
