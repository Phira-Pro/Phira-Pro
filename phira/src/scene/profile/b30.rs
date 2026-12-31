mod image;
mod suonasi;

pub(super) use image::encode_png;
pub(super) use suonasi::{query, QueryError};

#[derive(Clone)]
pub(super) struct Entry {
    pub label: String,
    pub score: u32,
    pub accuracy: f64,
    pub difficulty: f64,
    pub rks: f64,
}

#[derive(Clone)]
pub(super) struct Snapshot {
    pub rks: f64,
    pub phi: [Option<Entry>; 3],
    pub best: [Option<Entry>; 27],
}

impl Snapshot {
    pub fn is_empty(&self) -> bool {
        self.phi.iter().chain(&self.best).all(Option::is_none)
    }
}
