//! UViet core: host-neutral composition sessions and the shared
//! domain/configuration types.

#![forbid(unsafe_code)]

mod key;
mod outcome;
mod session;

#[cfg(test)]
mod tests;

pub use crate::key::{Key, KeyEvent};
pub use crate::outcome::{Disposition, Edit, Outcome};
pub use crate::session::{Config, Session};
pub use uvie::InputMethod;
