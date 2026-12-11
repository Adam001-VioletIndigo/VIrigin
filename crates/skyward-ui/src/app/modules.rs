//! KernelSU-style modules, read from the data partition by the runtime.
//!
//! The recovery only changes the marker files KernelSU itself reads. A
//! module is disabled by `disable` and marked for removal by `remove`; the
//! module's own directory is left alone so KernelSU can finish the work
//! when Android next starts. (VIrigin)

use super::*;

/// One directory under `/data/adb/modules`. (VIrigin)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    /// The directory's name, which is also KernelSU's module id.
    pub id: String,
    /// The `name` from `module.prop`, where it has one.
    pub title: String,
    /// The `version` from `module.prop`, where it has one.
    pub version: String,
    /// Whether KernelSU will load it: no `disable` marker.
    pub enabled: bool,
    /// Whether KernelSU will remove it on the next boot: `remove` marker.
    pub removed: bool,
}

impl Module {
    /// The name shown in the list.
    pub fn name(&self) -> &str {
        if self.title.is_empty() { &self.id } else { &self.title }
    }
}

impl App {
    /// What the runtime found in `/data/adb/modules`. (VIrigin)
    pub fn modules_read(&mut self, found: Result<Vec<Module>, String>) {
        self.state.modules = Some(found);
        if matches!(self.screen(), Screen::Modules | Screen::Module(_)) {
            self.refresh();
        }
    }

    /// How KernelSU's persistent safe-mode flag stands. (VIrigin)
    pub fn safe_mode_read(&mut self, on: bool) {
        if self.state.safe_mode != on {
            self.state.safe_mode = on;
            if matches!(self.screen(), Screen::Modules | Screen::Settings) {
                self.refresh();
            }
        }
    }

    /// The module the page at `index` shows, where the list still holds it.
    pub(super) fn module(&self, index: usize) -> Option<&Module> {
        self.state.modules.as_ref()?.as_ref().ok()?.get(index)
    }
}
