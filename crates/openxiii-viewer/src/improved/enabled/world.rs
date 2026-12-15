fn set_character_screen_url(vm: &mut Vm, url: &openxiii_vm::travel::Url) {
    vm.character_screen_from_url(url);
}

/// The co-op character screen of a network lobby: both players' pages, as in split screen.
fn lobby_two_pages(vm: &Vm, url: &openxiii_vm::travel::Url) -> bool {
    vm.lobby_two_pages(url)
}

fn character_camera(vm: &Vm, actor: Option<ObjId>, location: &mut [f32; 3], rotation: &mut [i32; 3]) -> Option<ObjId> {
    match vm.character_screen_view(0) {
        Some((l, r)) => {
            (*location, *rotation) = (l, r);
            None
        }
        None => actor,
    }
}

fn player_arms_mesh(vm: &Vm, actor: ObjId) -> Option<&str> {
    vm.arms_mesh_override(actor)
}

/// The co-op characters' versions of first-person mesh `mesh` for this level's players.
fn players_arms_meshes(vm: &Vm, mesh: &str) -> Vec<String> {
    vm.coop_arms_meshes(mesh)
}

/// The first-person arms prolonged past their cut on a wide display (Graphics: Enhanced), where a
/// view wider than 4:3 shows past the picture the game draws them in.
fn prolonged_arms(vm: &Vm) -> Option<openxiii_assets::arm_extension::Settings> {
    openxiii_vm::display_format::active(vm.engine.client.session_graphics).then_some(openxiii_assets::arm_extension::GAME)
}

/// The Enhancements page's Shadow distance (further shadows, more than 8 at once).
fn enhanced_shadow_settings(vm: &Vm) -> bool {
    vm.engine.client.session_graphics.enhancements().shadow_distance
}
