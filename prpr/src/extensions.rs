//! Observer-only extension boundary. Extensions cannot change chart or judgement state.
use crate::{config::Config, core::Chart, info::ChartInfo};

/// A top-level scene may opt into a read-only plugin overlay. No resource,
/// account, chart, judge or input handles cross the boundary.
#[derive(Clone, Copy)]
pub enum Overlay {
    Song,
    Replay,
    Ending,
    Game { time: f64, duration: f64, combo: u32, score: u32, accuracy: f64 },
}

type ChartObserver = fn(&Chart, &ChartInfo, &Config, &[u8]);
thread_local! { static CHART_OBSERVER: std::cell::Cell<Option<ChartObserver>> = const { std::cell::Cell::new(None) }; }
pub fn set_chart_observer(observer: ChartObserver) {
    CHART_OBSERVER.with(|it| it.set(Some(observer)));
}
pub fn chart_loaded(chart: &Chart, info: &ChartInfo, config: &Config, raw: &[u8]) {
    CHART_OBSERVER.with(|it| {
        if let Some(f) = it.get() {
            f(chart, info, config, raw);
        }
    });
}

/// Geometry policy selected by the host's optional rendering plugin.
/// The default keeps the resource pack's existing behaviour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum HoldBodyLayout {
    #[default]
    ResourcePack,
    TileFromTail,
    /// Move the visible tail towards the head by a fraction of the note width.
    Percy {
        tail_offset: f32,
    },
}

thread_local! {
    static HOLD_BODY_LAYOUT: std::cell::Cell<HoldBodyLayout> = const { std::cell::Cell::new(HoldBodyLayout::ResourcePack) };
}

pub fn set_hold_body_layout(layout: HoldBodyLayout) {
    HOLD_BODY_LAYOUT.with(|value| value.set(layout));
}

pub fn hold_body_layout() -> HoldBodyLayout {
    HOLD_BODY_LAYOUT.with(|value| value.get())
}
