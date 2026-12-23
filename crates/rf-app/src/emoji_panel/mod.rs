//! The packed data is also tested on hosts without the Windows keyboard layer.

pub(crate) mod data;
#[cfg(windows)]
mod grid;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod view;

#[cfg(windows)]
pub(crate) use host::{cancel, key, toggle};
