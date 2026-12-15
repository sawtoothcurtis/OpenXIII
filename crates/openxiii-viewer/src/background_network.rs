//! Android: a classic network game (UE2 net driver) keeps running while the app is in the
//! background. In XIII.exe, MainLoop keeps ticking a network game without the foreground
//! (UGameEngine::AllowBeingNotTicked is false with a net driver, main_loop.rs); a phone runs no
//! frame once its surface is gone, so a server on the phone froze its clients and a client phone
//! was timed out by its server. While suspended, frames run without drawing at the game's own
//! pace (EnforceTickRate in `end_image` sleeps between them). Single player and split screen stay
//! frozen in the background, as before; a lockstep co-op session has its own handling.

/// Frames without drawing are run: the app is in the background (its surface taken away), a
/// network driver exists, and this is not a lockstep co-op session.
pub(crate) fn wanted(suspended: bool, net_driver: bool, lockstep: bool) -> bool {
    suspended && net_driver && !lockstep
}

/// Time between two background frames for the game's MaxTickRate (`net_max_tick_rate`), bounded
/// to [10, 120] frames a second so that a zero or invalid rate never spins nor stalls.
pub(crate) fn period(max_tick_rate: f32) -> std::time::Duration {
    let rate = if max_tick_rate.is_finite() { max_tick_rate.clamp(10.0, 120.0) } else { 60.0 };
    std::time::Duration::from_secs_f64(1.0 / rate as f64)
}

#[cfg(target_os = "android")]
impl crate::App {
    /// Runs one frame without drawing when one is due (see the module), and sets the event loop
    /// to wake for the next one. Ends the background frames when they are no longer wanted.
    pub(crate) fn run_background_network(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        use winit::application::ApplicationHandler;
        use winit::event::WindowEvent;
        use winit::event_loop::ControlFlow;
        let net_driver = self.game.as_ref().is_some_and(|g| g.vm.ipdrv.net_driver.is_some());
        let lockstep = self.lockstep.is_some() || self.lockstep_intro.is_some();
        if !wanted(self.android_suspended, net_driver, lockstep) {
            if self.background_net_last.take().is_some() {
                event_loop.set_control_flow(ControlFlow::Wait);
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            return;
        }
        let Some(id) = self.window.as_ref().map(|w| w.id()) else { return };
        let period = period(self.game.as_mut().map_or(60.0, |g| g.vm.net_max_tick_rate()));
        let now = std::time::Instant::now();
        if self.background_net_last.is_none_or(|t| now - t >= period) {
            if self.background_net_last.is_none() {
                eprintln!("android: network game kept running in the background");
            }
            self.background_net_last = Some(now);
            self.background_frame = true;
            self.window_event(event_loop, id, WindowEvent::RedrawRequested);
            self.background_frame = false;
        }
        let next = self.background_net_last.unwrap_or(now) + period;
        event_loop.set_control_flow(ControlFlow::WaitUntil(next));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_suspended_network_game_runs() {
        assert!(wanted(true, true, false));
        // Single player and split screen (no net driver) stay frozen.
        assert!(!wanted(true, false, false));
        // In the foreground, the window's own redraws run the game.
        assert!(!wanted(false, true, false));
        // A lockstep co-op session is left to its own pause handling.
        assert!(!wanted(true, true, true));
        assert!(!wanted(true, false, true));
    }

    #[test]
    fn period_follows_the_tick_rate_within_bounds() {
        assert_eq!(period(60.0), std::time::Duration::from_secs_f64(1.0 / 60.0));
        assert_eq!(period(45.0), std::time::Duration::from_secs_f64(1.0 / 45.0));
        assert_eq!(period(0.0), std::time::Duration::from_secs_f64(1.0 / 10.0));
        assert_eq!(period(1000.0), std::time::Duration::from_secs_f64(1.0 / 120.0));
        assert_eq!(period(f32::NAN), std::time::Duration::from_secs_f64(1.0 / 60.0));
    }
}
