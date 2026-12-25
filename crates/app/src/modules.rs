//! The parts of Vstack that can be turned off. One that is off has no thread, no connection and nothing loaded. One
//! that is on waits for events of the system, and only works while something of it is visible.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Module {
    Clipboard,
}

/// Which ones are on. A new one starts off, so that an update never starts something by itself.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Modules {
    pub clipboard: bool,
}

impl Default for Modules {
    fn default() -> Self {
        Self { clipboard: true } // it was there before the others
    }
}

impl Modules {
    pub fn has(self, module: Module) -> bool {
        match module {
            Module::Clipboard => self.clipboard,
        }
    }

    pub fn set(&mut self, module: Module, on: bool) {
        match module {
            Module::Clipboard => self.clipboard = on,
        }
    }
}
