//! What Drawer's panel finds and works out (`launcher` shows it): the same as on the Mac, in
//! `macos/Sources/Drawer/Panel`. Both apps' tests run `shared/panel-cases.json`.

pub mod apps;
pub mod ranking;
pub mod sum;
pub mod units;
pub mod usage;
pub mod web;

#[cfg(test)]
mod cases;

/// What the panel needs between one opening and the next.
#[derive(Default)]
pub struct Panel {
    pub apps: apps::AppList,
    pub used: usage::Used,
}
