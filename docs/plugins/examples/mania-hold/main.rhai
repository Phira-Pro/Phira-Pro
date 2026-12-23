// Resolve the rendering policy once when the plugin is enabled or reloaded.
// Geometry and texture sampling remain in the host renderer.
fn on_hold_render(ctx, settings) {
    #{ layout: "tile_from_tail" }
}
