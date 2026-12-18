//! BO3 Mod Tools Setup (`bo3mt-setup`, formerly Gscode Setup): one window that installs, updates and removes what a bundle carries. The view model ([`model`]) is
//! pure and tested without a window; [`services`] does the IO through gsi-engine; [`view`] draws the model's
//! [`model::screen::Screen`] with Titanium.

pub mod app;
pub mod env;
#[cfg(feature = "fixtures")]
pub mod fixture;
pub mod handoff;
pub mod launch;
pub mod model;
pub mod payload;
#[cfg(feature = "chase")]
pub mod probe;
pub mod services;
#[cfg(feature = "fixtures")]
pub mod stories;
pub mod view;
