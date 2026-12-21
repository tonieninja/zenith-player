// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

//! Zenith: przewijanie środkowym przyciskiem, prędkość podaje wskaźnik (vendor/PATCHES.md).

use crate::animations::Instant;
use crate::animations::simulations::{PositionSimulation, Simulation};
use alloc::boxed::Box;
use core::pin::Pin;
use core::time::Duration;
#[cfg(not(feature = "std"))]
use num_traits::Float;

/// Prędkość w px/s dla odległości od miejsca wciśnięcia: jak w Chromium 15 px stoi, dalej potęga 2,2.
pub fn speed(distance: f32) -> f32 {
    if distance.abs() < 15. { 0. } else { distance.signum() * distance.abs().powf(2.2) * 0.008 }
}

pub struct Pan {
    /// W px/s; dodatnia przewija w dół, czyli zmniejsza położenie treści.
    pub speed: f32,
    /// Ruch stanął: brak prędkości albo koniec treści; następny ruch wskaźnika startuje go od nowa.
    pub done: bool,
    limit: Pin<Box<crate::Property<f32>>>,
    last: Instant,
    px: f32,
    rest: f32,
}

impl Pan {
    pub fn new(speed: f32, limit: Pin<Box<crate::Property<f32>>>, last: Instant, px: f32) -> Self {
        Self { speed, done: false, limit, last, px, rest: 0. }
    }
}

impl Simulation for Pan {
    fn step(&mut self, current: &mut f32, now: Instant) -> bool {
        // po dłuższej przerwie (zablokowane okno) treść nie skacze
        let dt = now.duration_since(self.last).min(Duration::from_millis(50));
        self.last = now;
        self.rest -= self.speed * dt.as_secs_f32();
        let whole = (self.rest / self.px).trunc() * self.px;
        self.rest -= whole;
        let end = self.limit.as_ref().get().min(0.);
        *current = (*current + whole).clamp(end, 0.);
        self.done = self.speed == 0.
            || (self.speed > 0. && *current <= end)
            || (self.speed < 0. && *current >= 0.);
        self.done
    }
}

impl PositionSimulation for Pan {
    fn remaining_distance(&self, _: Instant) -> f32 {
        0.
    }

    fn remaining_velocity(&self, _: Instant) -> f32 {
        -self.speed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animations::simulations::test_limit_property;

    #[test]
    fn pan_keeps_its_speed_and_stops_at_the_end() {
        assert_eq!(speed(10.), 0.);
        assert!(speed(100.) > 150. && speed(-300.) < -1500.);
        let mut now = Instant::default();
        let mut pan = Pan::new(400., test_limit_property(-100.), now, 1.);
        let mut y = 0.;
        for _ in 0..20 {
            now = now + Duration::from_millis(5);
            assert!(!pan.step(&mut y, now));
        }
        assert!((-41. ..=-39.).contains(&y), "{y}");
        for _ in 0..100 {
            now = now + Duration::from_millis(5);
            pan.step(&mut y, now);
        }
        assert_eq!((y, pan.done), (-100., true));
    }
}
