//! The parts of Vstack that can be turned off. One that is off has no thread, no connection and nothing loaded. One
//! that is on waits for events of the system, and only works while something of it is visible.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Module {
    Clipboard,
    /// Which apps use the network, and how fast.
    Network,
    /// The processor, memory, disks and programs.
    System,
    Devices,
    /// What is held to be dragged somewhere else.
    Shelf,
    /// To other devices, and from them.
    Share,
}

/// Which ones are on. A new one starts off, so that an update never starts something by itself.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Modules {
    pub clipboard: bool,
    pub network: bool,
    pub system: bool,
    pub devices: bool,
    pub shelf: bool,
    pub share: bool,
}

impl Default for Modules {
    fn default() -> Self {
        Self { clipboard: true, network: false, system: false, devices: false, shelf: false, share: false }
    }
}

impl Modules {
    pub fn has(self, module: Module) -> bool {
        match module {
            Module::Clipboard => self.clipboard,
            Module::Network => self.network,
            Module::System => self.system,
            Module::Devices => self.devices,
            Module::Shelf => self.shelf,
            Module::Share => self.share,
        }
    }

    pub fn set(&mut self, module: Module, on: bool) {
        match module {
            Module::Clipboard => self.clipboard = on,
            Module::Network => self.network = on,
            Module::System => self.system = on,
            Module::Devices => self.devices = on,
            Module::Shelf => self.shelf = on,
            Module::Share => self.share = on,
        }
    }
}
