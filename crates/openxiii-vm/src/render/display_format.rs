//! Screens that are not 4:3 (improved build only, never in the faithful build). The original game
//! only knows 4:3 modes (UD3DRenderDevice::GetAvailableRes, see `available_res`): its projection
//! keeps the player's FovAngle across the width, so a wider window cuts the top and
//! the bottom of the view, and its menus are laid out on a 640 × 480 grid stretched to the window.
//!
//! - 3D view, "Hor+": the vertical field of view is the one a 4:3 window of the same height would
//!   have, the extra width shows more on the sides. Narrower than 4:3 (portrait phone), nothing
//!   changes: the width keeps FovAngle and the height grows. Only the projection changes (render,
//!   visibility, WorldToScreen); FovAngle and every other value of the game stay as they are.
//! - Menus: drawn in the largest 4:3 frame centred in the window (gui.rs, `menu_frame`).
//! - HUD: already anchored to the margins with fixed pixel sizes; the parts the scripts scale by
//!   ClipX / 640 or by the window's ratio are laid out as on a 4:3 screen of the same height.
//!
//! In a 4:3 window every function here returns "no change", so the output stays identical.

/// Is the wide-screen display active? Faithful build: never; improved build with the Video
/// menu's Graphics: Original (the original's look) neither. Also off in this crate's unit tests:
/// the tests compare the menus and the view with the original's, which only knows 4:3.
#[allow(unused_imports)]
use openxiii_math::SimMath as _;
pub use crate::improved::visual_effects::wide_display as active;

/// Hor+ factor of a `width` × `height` window: the tangent of the horizontal half angle
/// (FovAngle / 2) is multiplied by it, which keeps the vertical field of view of a 4:3 window of
/// the same height. `None` when the display is off or the window is 4:3 or narrower.
pub fn hor_plus(width: u32, height: u32, graphics: crate::video_settings::SessionGraphics) -> Option<f32> {
    if !active(graphics) {
        return None;
    }
    hor_plus_factor(width, height)
}

/// First-person models (hands, weapons, held bodies) on a view of `aspect` (width / height) wider
/// than 4:3, improved build: the view's ratio to 4:3. They are drawn as on a 4:3 screen of the same
/// height, that picture centred on the crosshair (their size and place against the height and the
/// aim kept; `first_person_4_3_shift`). `None`: 4:3 or narrower, or the faithful build (across the width).
pub fn first_person_4_3(aspect: f32, graphics: crate::video_settings::SessionGraphics) -> Option<f32> {
    let k = aspect * 0.75;
    (k > 1.0 + 1e-6 && crate::improved::visual_effects::first_person_frame_4_3(graphics)).then_some(k)
}

/// Where the 4:3 first-person picture of `first_person_4_3` goes on a view alone on the screen:
/// centred on the crosshair as in a split-screen view (`true`), or with its right edge on the
/// view's (`false`). Split-screen views always centre it (`first_person_4_3_centred`).
pub const FIRST_PERSON_CENTRED_ALONE: bool = true;

/// Whether the 4:3 first-person picture is centred on the view's crosshair: each weapon keeps the
/// place it has under the aim on a 4:3 screen, and what passes the 4:3 picture (the bazooka's
/// tube) is still drawn.
pub fn first_person_4_3_centred(split_screen: bool) -> bool {
    split_screen || FIRST_PERSON_CENTRED_ALONE
}

/// Horizontal move (normalised device units) of the 4:3 first-person picture of `first_person_4_3`
/// (`k`: the view's ratio to 4:3): none when centred, else its right edge on the view's.
pub fn first_person_4_3_shift(k: f32, split_screen: bool) -> f32 {
    first_person_4_3_shift_for(k, first_person_4_3_centred(split_screen))
}

fn first_person_4_3_shift_for(k: f32, centred: bool) -> f32 {
    if centred { 0.0 } else { 1.0 - 1.0 / k }
}

/// `hor_plus` without the build check: window ratio / (4 / 3), `None` up to 4:3.
pub fn hor_plus_factor(width: u32, height: u32) -> Option<f32> {
    if width == 0 || height == 0 || u64::from(width) * 3 <= u64::from(height) * 4 {
        return None;
    }
    Some(width as f32 / height as f32 * 0.75)
}

/// Horizontal half angle (radians) widened by `hor_plus` for this window; the angle itself when
/// nothing changes (bit for bit).
pub fn widen_half(half: f32, window: (u32, u32), graphics: crate::video_settings::SessionGraphics) -> f32 {
    match hor_plus(window.0, window.1, graphics) {
        Some(k) => ((half as f64).dtan() * k as f64).datan() as f32,
        None => half,
    }
}

/// Horizontal field of view in degrees widened by `hor_plus`; `fov` itself when nothing changes.
pub fn widen_fov(fov: f32, window: (u32, u32), graphics: crate::video_settings::SessionGraphics) -> f32 {
    match hor_plus(window.0, window.1, graphics) {
        Some(_) => widen_half(fov.to_radians() * 0.5, window, graphics).to_degrees() * 2.0,
        None => fov,
    }
}

/// Factor on the tangent of the world's horizontal half angle for the Enhancements page's field of
/// view `chosen` (degrees), the player's FovAngle being `fov` and their DefaultFOV `default_fov`:
/// above 1 a wider world, below 1 a narrower one; `None` when it changes nothing. Like Hor+, it applies to the world's projection only (render,
/// visibility, WorldToScreen): first-person models keep the game's own angle, FovAngle and every
/// other value of the game stay as they are.
///
/// A zoom keeps its picture: the factor fades with the zoom's strength (the tangent ratio
/// `r = tan(fov / 2) / tan(default_fov / 2)`) along a smoothstep from r = 1 (the whole factor) to
/// r = 0.5 (none), so a scope that magnifies at least twice draws exactly as before, and the
/// zoom's own animation stays continuous.
pub fn chosen_fov_factor(chosen: u32, fov: f32, default_fov: f32) -> Option<f32> {
    if chosen == crate::enhancements::FOV_ORIGINAL || !fov.is_finite() || fov <= 0.0 {
        return None;
    }
    let default_fov = if default_fov > 0.0 { default_fov } else { crate::enhancements::FOV_ORIGINAL as f32 };
    let tan = |deg: f64| (deg.clamp(1.0, 170.0).to_radians() * 0.5).dtan();
    let base = tan(f64::from(default_fov));
    let full = tan(f64::from(chosen)) / base;
    let r = tan(f64::from(fov)) / base;
    let t = ((r - 0.5) / 0.5).clamp(0.0, 1.0);
    let s = t * t * (3.0 - 2.0 * t);
    let k = 1.0 + (full - 1.0) * s;
    ((k - 1.0).abs() > 1e-6).then_some(k as f32)
}

/// `chosen_fov_factor` with this machine's own choice (never a lockstep host's: each player sees
/// with theirs). None when the wide-screen display is off (faithful build, Graphics: Original),
/// and inside a lockstep step, whose visibility writes the game's state on both machines alike.
pub fn world_widen(fov: f32, default_fov: f32, graphics: crate::video_settings::SessionGraphics) -> Option<f32> {
    if !active(graphics) || graphics.in_step {
        return None;
    }
    chosen_fov_factor(crate::enhancements::local().fov, fov, default_fov)
}

/// Horizontal half angle (radians) widened by a `world_widen` factor; `half` itself without one.
pub fn widen_half_by(half: f32, factor: Option<f32>) -> f32 {
    match factor {
        Some(k) => ((half as f64).dtan() * k as f64).datan() as f32,
        None => half,
    }
}

/// Ratio of a view of `view` pixels as the same layout would have in a 4:3 window of the same
/// height (a split-screen half of a 16:9 window → the half of a 4:3 window). The view's own ratio
/// when nothing changes.
pub fn ratio_as_43(view: (f32, f32), window: (u32, u32), graphics: crate::video_settings::SessionGraphics) -> f32 {
    let ratio = view.0 / view.1.max(1.0);
    match hor_plus(window.0, window.1, graphics) {
        Some(k) => ratio / k,
        None => ratio,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factor_of_common_screens() {
        assert_eq!(hor_plus_factor(1280, 960), None);
        assert_eq!(hor_plus_factor(640, 480), None);
        assert_eq!(hor_plus_factor(1080, 2400), None);
        assert!((hor_plus_factor(1920, 1080).unwrap() - 4.0 / 3.0).abs() < 1e-6);
        assert!((hor_plus_factor(1920, 1200).unwrap() - 1.2).abs() < 1e-6);
        assert!((hor_plus_factor(2560, 1080).unwrap() - 1.777_777_8).abs() < 1e-6);
    }

    #[test]
    fn vertical_field_kept() {
        // 85° across a 4:3 window: vertical tangent tan(42.5°) / (4/3). In 16:9 with the factor,
        // the vertical tangent is the same.
        let t = 42.5f64.to_radians().dtan();
        let k = hor_plus_factor(1920, 1080).unwrap() as f64;
        let vertical_16_9 = t * k / (1920.0 / 1080.0);
        assert!((vertical_16_9 - t * 0.75).abs() < 1e-6);
    }

    #[test]
    fn chosen_field_of_view() {
        // The original's choice: nothing, whatever the angle.
        for fov in [10.0, 50.0, 85.0, 100.0] {
            assert_eq!(chosen_fov_factor(85, fov, 85.0), None);
        }
        // The normal view gets the chosen angle exactly.
        for chosen in [70u32, 75, 80, 90, 100, 110, 120] {
            let k = chosen_fov_factor(chosen, 85.0, 85.0).expect("widened") as f64;
            let drawn = 2.0 * ((42.5f64.to_radians()).dtan() * k).datan().to_degrees();
            assert!((drawn - chosen as f64).abs() < 1e-3, "{chosen}: {drawn}");
        }
        // A scope (FovAngle 10.624, 25, 40) keeps its picture exactly, wider or narrower; a light
        // zoom keeps part of the factor.
        for chosen in [70u32, 120] {
            for zoom in [10.624, 25.0, 40.0] {
                assert_eq!(chosen_fov_factor(chosen, zoom, 85.0), None, "{chosen} {zoom}");
            }
            let light = chosen_fov_factor(chosen, 70.0, 85.0).expect("light zoom");
            let whole = chosen_fov_factor(chosen, 85.0, 85.0).unwrap();
            assert!((light - 1.0).signum() == (whole - 1.0).signum() && (light - 1.0).abs() < (whole - 1.0).abs(), "{chosen}");
            // Continuous through a zoom's animation (FovAngle 85 down to 10, 0.05° steps), always
            // between the whole factor and none.
            let mut last = whole;
            let mut fov = 85.0f32;
            while fov > 10.0 {
                let k = chosen_fov_factor(chosen, fov, 85.0).unwrap_or(1.0);
                assert!((k - last).abs() < 0.01 && (k - 1.0).abs() <= (whole - 1.0).abs() + 1e-6, "{chosen} {fov}: {last} -> {k}");
                last = k;
                fov -= 0.05;
            }
        }
        // Wider than the default (a cinematic's angle): the whole factor.
        assert_eq!(chosen_fov_factor(110, 95.0, 85.0), chosen_fov_factor(110, 85.0, 85.0));
        assert_eq!(widen_half_by(0.7, None).to_bits(), 0.7f32.to_bits());
    }

    #[test]
    fn first_person_picture_place() {
        for (w, h) in [(1920.0f32, 1080.0f32), (2560.0, 1080.0), (1920.0, 1200.0), (3840.0, 1080.0)] {
            let k = w / h * 0.75;
            // Alone on the screen and in split screen alike: centred on the crosshair, its edges
            // at ±1 / k in NDC (the weapon's distance to the crosshair as on a 4:3 screen).
            assert_eq!(first_person_4_3_shift(k, false), 0.0, "{w}x{h}");
            assert_eq!(first_person_4_3_shift(k, true), 0.0, "{w}x{h}");
            assert!(first_person_4_3_centred(false) && first_person_4_3_centred(true));
            // The right-edge placing (FIRST_PERSON_CENTRED_ALONE = false): the 4:3 picture spans
            // 2 / k of the view's 2 units, its right edge at 1 - 1 / k + 1 / k = 1.
            let shift = first_person_4_3_shift_for(k, false);
            assert!((shift + 1.0 / k - 1.0).abs() < 1e-6 && shift > 0.0, "{w}x{h}");
        }
    }

    #[test]
    fn faithful_build_never_changes() {
        // These crate tests are built without the improved feature unless asked for.
        if !cfg!(feature = "improved") {
            assert_eq!(hor_plus(1920, 1080, Default::default()), None);
            assert_eq!(widen_fov(85.0, (1920, 1080), Default::default()).to_bits(), 85f32.to_bits());
        }
        assert_eq!(widen_half(0.7, (1280, 960), Default::default()).to_bits(), 0.7f32.to_bits());
    }
}
