// The preview hides behind terrain by the world's depth: keep it for `world_drawn`.
fn effortless_building_render_needs(needs: &mut RenderNeeds) {
    if effortless_building::preview::wants_world_depth() {
        needs.world_depth = true;
    }
}
