fn set_character_screen_url(_vm: &mut Vm, _url: &openxiii_vm::travel::Url) {}

fn lobby_two_pages(_vm: &Vm, _url: &openxiii_vm::travel::Url) -> bool {
    false
}

fn character_camera(_vm: &Vm, actor: Option<ObjId>, _location: &mut [f32; 3], _rotation: &mut [i32; 3]) -> Option<ObjId> {
    actor
}

fn player_arms_mesh(_vm: &Vm, _actor: ObjId) -> Option<&str> {
    None
}

fn players_arms_meshes(_vm: &Vm, _mesh: &str) -> Vec<String> {
    Vec::new()
}

fn prolonged_arms(_vm: &Vm) -> Option<openxiii_assets::arm_extension::Settings> {
    None
}

fn enhanced_shadow_settings(_: &Vm) -> bool {
    false
}
