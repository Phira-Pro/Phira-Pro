//! The display clock stays live without calling the plugin or formatting text every frame.
use chrono::{DateTime, Local};
use std::{
    cell::RefCell,
    time::{SystemTime, UNIX_EPOCH},
};

pub fn display(draw: impl FnOnce(&str)) {
    thread_local! {
        static TIME: RefCell<(u64, String)> = const { RefCell::new((u64::MAX, String::new())) };
    }
    let now = SystemTime::now();
    let second = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    TIME.with(|slot| {
        let mut cached = slot.borrow_mut();
        if cached.0 != second {
            *cached = (second, DateTime::<Local>::from(now).format("%H:%M:%S").to_string());
        }
        draw(&cached.1);
    });
}
