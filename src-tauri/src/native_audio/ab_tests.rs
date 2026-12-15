use super::{ab_jump, ab_range};

#[test]
fn range_needs_b_after_a() {
    assert_eq!(ab_range(Some(10.0), Some(25.0)), Some((10.0, 25.0)));
    assert_eq!(ab_range(Some(10.0), Some(10.1)), None);
    assert_eq!(ab_range(Some(25.0), Some(10.0)), None);
    assert_eq!(ab_range(Some(10.0), None), None);
    assert_eq!(ab_range(Some(f64::NAN), Some(20.0)), None);
}

#[test]
fn jumps_back_to_a_at_b() {
    let ab = Some((10.0, 25.0));
    assert_eq!(ab_jump(ab, 20.0), None);
    assert_eq!(ab_jump(ab, 24.98), Some(10.0));
    assert_eq!(ab_jump(ab, 40.0), Some(10.0));
    assert_eq!(ab_jump(None, 40.0), None);
}
