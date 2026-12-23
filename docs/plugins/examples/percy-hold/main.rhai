// The offset is measured in full note widths.
// The host keeps the resource pack's body rendering behavior.
fn on_hold_render(ctx, settings) {
    #{ layout: "percy", tail_offset: settings.tail_offset }
}
