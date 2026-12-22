//! Poza Windowsem Zenith nie gra przez wtyczki VST3; te same nazwy co w `vst.rs`, żeby reszta nie pytała o system.

#[derive(Clone, PartialEq)]
pub struct Found {
    pub path: String,
    pub cid: String,
    pub name: String,
    pub vendor: String,
}

#[derive(Clone)]
pub struct Saved {
    pub what: Found,
    pub on: bool,
    pub state: [String; 2],
}

pub const MAX: usize = 4;

pub struct Rack;

impl Rack {
    pub fn new(_: u32) -> Self {
        Rack
    }

    pub fn process(&mut self, _: &mut [f32]) {}
}

pub fn live() -> bool {
    false
}

pub fn run_scan() -> bool {
    false
}

pub fn scan() -> Vec<Found> {
    Vec::new()
}

pub fn chain() -> Vec<(Saved, Option<String>)> {
    Vec::new()
}

pub fn set(_: Vec<Saved>) {}

pub fn show(_: usize) {}

pub fn init() {}

pub fn quit() {}
