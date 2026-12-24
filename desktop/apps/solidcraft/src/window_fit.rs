//! Keeping the restored window reachable.
//!
//! The window comes back where it was left. After a monitor was unplugged, the scale changed or
//! the settings came from a larger screen, that can put its title bar above the top edge or
//! under the taskbar, out of reach of the mouse. [`fit`] pulls a window back into the monitor's
//! work area (the screen without the taskbar), in whatever unit the caller measures both, as
//! long as it is the same one.
//!
//! It also keeps the minimum inner size inside the current monitor ([`MinSizeKeeper`]). At high
//! DPI a 1920x1080 monitor is only 960x540 points, so the nominal 960x600 minimum asked for a
//! 1920x1200 pixel window and cut off its bottom. The keeper also re-sends the size when the
//! scale changes: on X11 winit stores the minimum as physical pixels, so a minimum set at 200 %
//! otherwise stayed 1920x1200 after switching back to 100 % and could not shrink.

/// A rectangle: left, top, width, height.
#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[cfg(any(target_os = "windows", test))]
impl Area {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Area { x, y, w, h }
    }
    fn right(self) -> f32 {
        self.x + self.w
    }
    fn bottom(self) -> f32 {
        self.y + self.h
    }
    fn sane(self) -> bool {
        [self.x, self.y, self.w, self.h].iter().all(|v| v.is_finite()) && self.w > 0.0 && self.h > 0.0
    }
}

/// How much of the title bar must stay over the work area at least, to grab it.
#[cfg(any(target_os = "windows", test))]
pub const REACHABLE: f32 = 100.0;
/// The size a window gets when its saved geometry is unusable, before it is fitted to the screen.
#[cfg(any(target_os = "windows", test))]
pub const DEFAULT_SIZE: (f32, f32) = (1600.0, 1000.0);
/// The nominal smallest inner size, in egui points.
pub const MIN_SIZE: (f32, f32) = (960.0, 600.0);
/// When the nominal minimum does not fit a monitor (a small logical screen at high DPI), both
/// the minimum and the fitted size are limited to this share of it, leaving room for panels.
#[cfg(any(target_os = "linux", test))]
const SMALL_SCREEN_SHARE: f32 = 0.9;

#[cfg(any(target_os = "linux", test))]
fn sane_monitor(monitor: Option<(f32, f32)>) -> Option<(f32, f32)> {
    monitor.filter(|(w, h)| w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0)
}

/// The inner size the window may not go below on a monitor of `monitor` points: `min`, or its
/// share of the monitor when `min` does not fit there. An unknown monitor leaves `min` as is.
#[cfg(any(target_os = "linux", test))]
pub fn min_for_monitor(min: (f32, f32), monitor: Option<(f32, f32)>) -> (f32, f32) {
    let Some((w, h)) = sane_monitor(monitor) else { return min };
    if min.0 <= w && min.1 <= h {
        min
    } else {
        (min.0.min(w * SMALL_SCREEN_SHARE), min.1.min(h * SMALL_SCREEN_SHARE))
    }
}

/// `inner` clamped to what fits on `monitor` (in points), but never below `min`; `None` when
/// the monitor size is unknown, `inner` is unusable, or it already fits.
#[cfg(any(target_os = "linux", test))]
pub fn fit_size(inner: (f32, f32), monitor: Option<(f32, f32)>, min: (f32, f32)) -> Option<(f32, f32)> {
    let (w, h) = sane_monitor(monitor)?;
    if !inner.0.is_finite() || !inner.1.is_finite() || inner.0 <= 0.0 || inner.1 <= 0.0 {
        return None;
    }
    let nominal_fits = min.0 <= w && min.1 <= h;
    let min = min_for_monitor(min, Some((w, h)));
    let (max_w, max_h) = if nominal_fits { (w, h) } else { (w * SMALL_SCREEN_SHARE, h * SMALL_SCREEN_SHARE) };
    let target = (inner.0.clamp(min.0, max_w), inner.1.clamp(min.1, max_h));
    (target != inner).then_some(target)
}

/// What to tell the window after its monitor or scale changed.
#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SizeUpdate {
    /// The minimum inner size in points.
    pub min: (f32, f32),
    /// An inner size to request when the current one is outside `min..=monitor`.
    pub resize: Option<(f32, f32)>,
}

/// The minimum size last sent to the window. On every monitor, scale, UI-zoom or nominal-minimum
/// change [`Self::update`] answers what to send; stable frames answer `None`.
#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
pub struct MinSizeKeeper {
    applied: Option<(u32, u32, u32, Option<(u32, u32)>)>,
}

#[cfg(any(target_os = "linux", test))]
impl MinSizeKeeper {
    /// `scale` is the current pixels per point (UI zoom times native scale), `monitor` and
    /// `inner` are in egui points. The scale is part of the key because winit on X11 stores the
    /// minimum as physical pixels and does not rescale a physical minimum on a DPI change, so
    /// the minimum has to be sent again after every scale change.
    pub fn update(&mut self, scale: Option<f32>, monitor: Option<(f32, f32)>, inner: (f32, f32)) -> Option<SizeUpdate> {
        let scale = scale.filter(|s| s.is_finite() && *s > 0.0)?;
        let monitor = sane_monitor(monitor);
        let min = min_for_monitor(MIN_SIZE, monitor);
        let key = (
            min.0.to_bits(),
            min.1.to_bits(),
            scale.to_bits(),
            monitor.map(|(w, h)| (w.to_bits(), h.to_bits())),
        );
        if self.applied == Some(key) {
            return None;
        }
        self.applied = Some(key);
        Some(SizeUpdate { min, resize: fit_size(inner, monitor, MIN_SIZE) })
    }
}

/// `window` moved and shrunk so that it can be reached on `work`: no larger than the work area
/// (but not below `min`), the title bar not above the work area's top, the window not below its
/// bottom, and at least [`REACHABLE`] of it over the work area horizontally. A window that is
/// fine is returned unchanged. Geometry that makes no sense (not finite, empty), or a work
/// area that does not, gives the default size centred on the work area.
#[cfg(any(target_os = "windows", test))]
pub fn fit(window: Area, work: Area, min: (f32, f32)) -> Area {
    if !work.sane() {
        return window;
    }
    let min = (min.0.min(work.w), min.1.min(work.h));
    if !window.sane() {
        let w = DEFAULT_SIZE.0.min(work.w * 0.9).max(min.0);
        let h = DEFAULT_SIZE.1.min(work.h * 0.9).max(min.1);
        return Area::new(work.x + (work.w - w) / 2.0, work.y + (work.h - h) / 2.0, w, h);
    }
    let w = window.w.clamp(min.0, work.w);
    let h = window.h.clamp(min.1, work.h);
    let reach = REACHABLE.min(w);
    // A window that had to shrink goes fully onto the screen; one that fits may keep straddling two.
    let x = if w < window.w { window.x.max(work.x).min(work.right() - w) } else { window.x.max(work.x + reach - w).min(work.right() - reach) };
    let y = window.y.min(work.bottom() - h).max(work.y);
    Area::new(x, y, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Area = Area::new(0.0, 0.0, 2560.0, 1400.0);
    const MIN: (f32, f32) = (960.0, 600.0);

    #[test]
    fn a_window_on_screen_is_left_alone() {
        let w = Area::new(300.0, 120.0, 1600.0, 1000.0);
        assert_eq!(fit(w, WORK, MIN), w);
    }

    #[test]
    fn a_title_bar_above_the_top_or_under_the_taskbar_comes_back() {
        let fitted = fit(Area::new(300.0, -400.0, 1600.0, 1000.0), WORK, MIN);
        assert_eq!((fitted.y, fitted.h), (0.0, 1000.0));
        let fitted = fit(Area::new(300.0, 1300.0, 1600.0, 1000.0), WORK, MIN);
        assert_eq!(fitted.y + fitted.h, 1400.0);
        // A taskbar at the top moves the work area down.
        let below_bar = Area::new(0.0, 48.0, 2560.0, 1352.0);
        assert_eq!(fit(Area::new(300.0, 0.0, 1600.0, 1000.0), below_bar, MIN).y, 48.0);
    }

    #[test]
    fn a_window_from_a_monitor_that_is_gone_keeps_a_grabbable_part_on_screen() {
        let right = fit(Area::new(5000.0, 100.0, 1600.0, 1000.0), WORK, MIN);
        assert_eq!(right.x, 2560.0 - REACHABLE);
        let left = fit(Area::new(-4000.0, 100.0, 1600.0, 1000.0), WORK, MIN);
        assert_eq!(left.x + left.w, REACHABLE);
    }

    #[test]
    fn a_window_larger_than_the_screen_shrinks_to_it() {
        let small = Area::new(0.0, 0.0, 1280.0, 720.0);
        let fitted = fit(Area::new(-20.0, -30.0, 3200.0, 2000.0), small, MIN);
        assert_eq!(fitted, small);
        // Never below the minimum, unless the screen itself is smaller.
        assert_eq!(fit(Area::new(0.0, 0.0, 100.0, 100.0), WORK, MIN).w, 960.0);
        assert_eq!(fit(Area::new(0.0, 0.0, 100.0, 100.0), Area::new(0.0, 0.0, 800.0, 500.0), MIN).h, 500.0);
    }

    #[test]
    fn unusable_geometry_is_centred_at_a_sensible_size() {
        for bad in [Area::new(f32::NAN, 0.0, 1600.0, 1000.0), Area::new(0.0, 0.0, 0.0, 0.0), Area::new(0.0, 0.0, f32::INFINITY, 10.0)] {
            let fitted = fit(bad, WORK, MIN);
            assert_eq!(fitted, Area::new(480.0, 200.0, 1600.0, 1000.0));
        }
        let small = Area::new(100.0, 50.0, 1366.0, 728.0);
        let fitted = fit(Area::new(f32::NAN, 0.0, 1.0, 1.0), small, MIN);
        assert!(fitted.w <= small.w && fitted.h <= small.h && fitted.x >= small.x && fitted.y >= small.y);
        // No work area to go by: nothing to change.
        let w = Area::new(1.0, 2.0, 3.0, 4.0);
        assert_eq!(fit(w, Area::new(0.0, 0.0, 0.0, 0.0), MIN), w);
    }

    #[test]
    fn a_normal_screen_keeps_the_nominal_minimum() {
        // 1920x1080 at 100 % is 1920x1080 points; 4K at 200 % is also 1920x1080 points.
        let monitor = Some((1920.0, 1080.0));
        assert_eq!(min_for_monitor(MIN, monitor), MIN);
        assert_eq!(fit_size((1600.0, 1000.0), monitor, MIN), None);
        assert_eq!(fit_size((960.0, 600.0), monitor, MIN), None);
        assert_eq!(min_for_monitor(MIN, None), MIN);
        assert_eq!(fit_size((1600.0, 1000.0), None, MIN), None);
        // A nonsensical monitor is unknown, not a reason to limit the window.
        assert_eq!(min_for_monitor(MIN, Some((0.0, 0.0))), MIN);
        assert_eq!(min_for_monitor(MIN, Some((f32::NAN, 1080.0))), MIN);
    }

    #[test]
    fn a_small_logical_screen_at_high_dpi_limits_the_minimum_and_the_window() {
        // 192 DPI on 1920x1080 gives a 960x540 point monitor. The old 960x600 minimum made the
        // window 1920x1200 pixels, taller than the 1080 pixel screen.
        let monitor = Some((960.0, 540.0));
        let min = min_for_monitor(MIN, monitor);
        assert_eq!(min, (864.0, 486.0));
        assert!(min.0 <= 960.0 && min.1 <= 540.0);
        // The initial 960x540 point window also shrinks to leave room for panels.
        assert_eq!(fit_size((960.0, 540.0), monitor, MIN), Some((864.0, 486.0)));
        assert_eq!(fit_size(min, monitor, MIN), None);
        // A window smaller than the new minimum grows to it.
        assert_eq!(fit_size((600.0, 400.0), monitor, MIN), Some(min));
    }

    #[test]
    fn switching_back_to_96_dpi_restores_the_minimum_and_resizes_the_window() {
        let mut keeper = MinSizeKeeper::default();
        let high = keeper.update(Some(2.0), Some((960.0, 540.0)), (960.0, 540.0)).expect("first frame sets the minimum");
        assert_eq!((high.min, high.resize), ((864.0, 486.0), Some((864.0, 486.0))));
        assert_eq!(keeper.update(Some(2.0), Some((960.0, 540.0)), (864.0, 486.0)), None, "a stable frame sends nothing");

        // Back at 96 DPI the monitor is 1920x1080 points and the minimum is 960x600 again, not
        // the 192 DPI physical minimum; the window, still 864x486 points, grows to the minimum.
        let back = keeper.update(Some(1.0), Some((1920.0, 1080.0)), (864.0, 486.0)).expect("the scale change resends it");
        assert_eq!((back.min, back.resize), ((960.0, 600.0), Some((960.0, 600.0))));
        assert_eq!(keeper.update(Some(1.0), Some((1920.0, 1080.0)), (960.0, 600.0)), None);
        // Once resized by the user, a smaller window is only limited by the restored minimum.
        assert_eq!(fit_size((1000.0, 700.0), Some((1920.0, 1080.0)), MIN), None);
        assert_eq!(fit_size((500.0, 400.0), Some((1920.0, 1080.0)), MIN), Some(MIN));
    }

    #[test]
    fn a_scale_change_always_resends_the_same_minimum() {
        // 4K at 200 % and at 100 % both report a 1920x1080 point monitor and the same 960x600
        // minimum. The minimum is still sent again on the scale change, because X11 winit keeps
        // the previous physical minimum otherwise.
        let mut keeper = MinSizeKeeper::default();
        let first = keeper.update(Some(2.0), Some((1920.0, 1080.0)), (1200.0, 800.0)).expect("first frame");
        assert_eq!((first.min, first.resize), (MIN, None));
        assert_eq!(keeper.update(Some(2.0), Some((1920.0, 1080.0)), (1200.0, 800.0)), None);
        let changed = keeper.update(Some(1.0), Some((1920.0, 1080.0)), (1200.0, 800.0)).expect("scale change");
        assert_eq!((changed.min, changed.resize), (MIN, None));
        // Without a usable scale nothing is sent yet.
        assert_eq!(MinSizeKeeper::default().update(None, Some((1920.0, 1080.0)), (1200.0, 800.0)), None);
    }
}
