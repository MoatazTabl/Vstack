//! What the popup decides the same way on every system: what a copy is, what the list shows, and what the
//! history still has to hear. No window, clipboard or D-Bus code.

pub use vstack_kind::Rank;

pub mod arrivals;
pub mod face;
pub mod files;
pub mod html;
pub mod kind;
pub mod large;
pub mod links;
pub mod list;
pub mod pause;
pub mod qr;
pub mod queue;
pub mod sequence;
pub mod share;
pub mod shelf;
pub mod speed;
pub mod state;
pub mod traffic;
pub mod usage;
pub mod words;
