//! Temporary high resolution while scrolling or typing on Windows. A hidden or idle
//! window should not keep a high frequency system timer running.
use std::time::{Duration, Instant};

#[cfg(windows)]
#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(period: u32) -> u32;
    fn timeEndPeriod(period: u32) -> u32;
}
struct Period;
impl Drop for Period {
    fn drop(&mut self) {
        #[cfg(windows)]
        // SAFETY: only created after one successful, matching request.
        unsafe {
            timeEndPeriod(1);
        }
    }
}
#[derive(Default)]
pub struct ScrollClock(Option<(Instant, Period)>);
impl ScrollClock {
    pub fn touch(&mut self) {
        if let Some((when, _)) = &mut self.0 {
            *when = Instant::now();
            return;
        }
        #[cfg(windows)]
        // SAFETY: this WinMM request takes only a period, no caller-owned pointers.
        if unsafe { timeBeginPeriod(1) } == 0 {
            self.0 = Some((Instant::now(), Period));
        }
    }
    pub fn expire(&mut self) {
        if self
            .0
            .as_ref()
            .is_some_and(|(when, _)| when.elapsed() > Duration::from_millis(550))
        {
            self.0 = None;
        }
    }
}
