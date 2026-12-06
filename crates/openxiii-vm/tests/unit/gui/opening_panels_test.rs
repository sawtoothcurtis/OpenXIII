//! The picture angle of the level's opening comic panels (XIIIBaseHud.DrawCartoonWindowBis).

/// The panels' picture angle carries both factors on the tangent of DefaultFOV's half angle.
#[test]
fn panel_shot_angle_carries_both_factors() {
    let t = |deg: f32| ((deg as f64).to_radians() * 0.5).tan();
    let a = super::panel_shot_angle(85.0, (Some(1.25), Some(16.0 / 9.0 * 0.75), Some(16.0 / 9.0 * 0.75)));
    assert!((t(a) / t(85.0) - 1.25 * 4.0 / 3.0).abs() < 1e-5, "{a}");
    assert!((super::panel_shot_angle(85.0, (None, None, None)) - 85.0).abs() < 1e-4);
    // The stretch does not change the horizontal angle.
    assert_eq!(super::panel_shot_angle(85.0, (None, Some(1.5), None)), super::panel_shot_angle(85.0, (None, Some(1.5), Some(2.0))));
}
