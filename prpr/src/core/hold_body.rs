//! Hold geometry with independent official-chart body speed.
/// `body_speed` is in normalized chart units/second, after projection/scaling.
/// Native RPE holds keep their integrated tail when the override is absent.
pub(crate) fn tail_height(head: f64, start: f64, end: f64, now: f64, body_speed: Option<f64>, integrated_tail: f64, legacy: bool) -> f64 {
    if legacy {
        return integrated_tail;
    }
    body_speed.map_or(integrated_tail, |speed| head + (end - now.max(start)).max(0.) * speed)
}

/// Number of texture periods visible from the tail towards the head.
pub(crate) fn tail_tile_repeats(length: f32, width: f32, body_aspect: f32) -> Option<f32> {
    let period = width * body_aspect;
    if !length.is_finite() || !period.is_finite() || length <= 0. || period <= 0. {
        return None;
    }
    let repeats = length / period;
    repeats.is_finite().then_some(repeats)
}

/// Shift only the rendered tail towards the head. The chart's end time and
/// integrated height remain unchanged.
pub(crate) fn percy_tail(top: f32, width: f32, offset: f32) -> f32 {
    top - width * offset
}

#[cfg(test)]
mod tests {
    use super::{percy_tail, tail_height, tail_tile_repeats};

    #[test]
    fn percy_shortens_the_visible_tail_without_changing_the_head() {
        assert_eq!(percy_tail(10., 2., 0.5), 9.);
        assert_eq!(percy_tail(10., 2., 0.), 10.);
        assert!(percy_tail(0.5, 2., 0.5) <= 0.);
        assert_eq!(percy_tail(-2., 2., 0.5), -3.);
    }

    #[test]
    fn tail_tiles_keep_their_size_as_the_body_shortens() {
        assert_eq!(tail_tile_repeats(2.5, 2., 0.5), Some(2.5));
        assert_eq!(tail_tile_repeats(2.25, 2., 0.5), Some(2.25));
        assert_eq!(tail_tile_repeats(10000., 2., 0.5), Some(10000.));
        assert!(tail_tile_repeats(1., 2., 0.).is_none());
        assert!(tail_tile_repeats(-1., 2., 0.5).is_none());
    }
    #[test]
    fn official_length_does_not_follow_line_speed_changes() {
        for integral in [-100., 0., 1000.] {
            assert_eq!(tail_height(10., 2., 4., 1., Some(5.), integral, false), 20.);
        }
    }
    #[test]
    fn held_body_shrinks_by_remaining_time() {
        assert_eq!(tail_height(0., 2., 4., 2., Some(5.), 100., false), 10.);
        assert_eq!(tail_height(0., 2., 4., 3., Some(5.), 100., false), 5.);
        assert_eq!(tail_height(0., 2., 4., 5., Some(5.), 100., false), 0.);
    }
    #[test]
    fn native_rpe_integral_tail_is_unchanged() {
        for legacy in [false, true] {
            assert_eq!(tail_height(10., 2., 4., 1., None, 37., legacy), 37.);
            assert_eq!(tail_height(0., 2., 4., 3., None, -2., legacy), -2.);
        }
    }
    #[test]
    fn constant_speed_matches_the_existing_integral() {
        for legacy in [false, true] {
            assert_eq!(tail_height(10., 2., 4., 1., Some(5.), 20., legacy), 20.);
            assert_eq!(tail_height(0., 2., 4., 3., Some(5.), 5., legacy), 5.);
        }
    }
    #[test]
    fn legacy_mode_restores_exact_integral_even_with_independent_speed() {
        for now in [1., 2., 3., 4.] {
            for integral in [-2., 0., 37., 1000.] {
                assert_eq!(tail_height(10., 2., 4., now, Some(5.), integral, true), integral);
            }
        }
    }
}
