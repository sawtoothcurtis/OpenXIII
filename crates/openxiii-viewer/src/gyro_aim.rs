//! Android: aiming by moving the phone (GyroAim.java, an option of the Edit panel, off by default).
//! The phone's turns become mouse movements, the same path as a finger on the screen: the game's
//! mouse sensitivity, its inverted axis and network play apply to them as to the mouse. With the
//! option off, the sensor is not read and nothing arrives here.

use std::time::Duration;

/// Mouse counts for one radian of the phone, so that the view turns by the phone's own angle with
/// the game's default settings (MouseSensitivity=3, Axis aMouseX Speed=6.0, 85 degree view): one count
/// turns the view by 35.08 rotator units (65536 a turn), measured at 30, 60 and 100 frames a second.
pub(crate) const COUNTS_PER_RADIAN: f32 = 297.3;

/// No frame for this long (a level loading): how the phone moved meanwhile is forgotten, the view
/// does not jump when the game comes back.
const STALE: Duration = Duration::from_millis(500);

/// Mouse movement (right, down) for the phone's `turns` (yaw to the right, pitch downwards, in
/// radians) received since the last frame, `gap` ago. None when the phone sent nothing, or while
/// the player is not playing (menus, co-op lobby).
pub(crate) fn mouse_counts(turns: &[(f32, f32)], playing: bool, gap: Duration) -> Option<(f32, f32)> {
    if turns.is_empty() || !playing || gap >= STALE {
        return None;
    }
    let (yaw, pitch) = turns.iter().fold((0.0, 0.0), |(x, y), t| (x + t.0, y + t.1));
    Some((yaw * COUNTS_PER_RADIAN, pitch * COUNTS_PER_RADIAN))
}

#[cfg(test)]
mod tests {
    use super::{mouse_counts, COUNTS_PER_RADIAN, STALE};
    use std::time::Duration;

    const FRAME: Duration = Duration::from_millis(16);

    #[test]
    fn nothing_moves_without_the_gyroscope() {
        assert_eq!(mouse_counts(&[], true, FRAME), None);
    }

    #[test]
    fn a_turn_gives_its_counts_however_it_is_cut() {
        let whole = mouse_counts(&[(0.5, -0.25)], true, FRAME).unwrap();
        assert_eq!(whole, (0.5 * COUNTS_PER_RADIAN, -0.25 * COUNTS_PER_RADIAN));
        let cut = mouse_counts(&[(0.05, -0.025); 10], true, FRAME).unwrap();
        assert!((cut.0 - whole.0).abs() < 0.01 && (cut.1 - whole.1).abs() < 0.01, "{cut:?} {whole:?}");
    }

    #[test]
    fn ignored_outside_the_game_and_after_a_load() {
        assert_eq!(mouse_counts(&[(0.5, 0.5)], false, FRAME), None);
        assert_eq!(mouse_counts(&[(0.5, 0.5)], true, STALE), None);
    }
}
