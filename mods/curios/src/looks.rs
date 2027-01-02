//! How another mod changes the look of a kind of slot in the window: `ICurioSlotExtension`. Curios itself changes none.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use mod_api::{ClientHost, ItemStack, Text};

use crate::rules::Slot;

/// Only about what the player sees. What is in the slot stays the same.
#[allow(unused_variables)]
pub trait Look: Send + Sync + 'static {
    /// `getDisplayStack`: what the slot shows instead of the `stack` in it.
    fn shows(&self, host: &dyn ClientHost, slot: Slot<'_>, stack: Option<&ItemStack>) -> Option<ItemStack> {
        stack.cloned()
    }
    /// `getSlotTooltip`: the lines at an empty slot, each with its colour. `advanced` is what F3 + H turns on.
    fn lines(&self, host: &dyn ClientHost, slot: Slot<'_>, lines: Vec<(Text, u32)>, advanced: bool) -> Vec<(Text, u32)> {
        lines
    }
}

static LOOKS: LazyLock<RwLock<HashMap<String, Arc<dyn Look>>>> = LazyLock::new(Default::default);

/// `registerSlotExtension`. The game stops when two mods change the same slot, as in the original.
pub fn register(ids: &[&str], look: Arc<dyn Look>) {
    assert!(!ids.is_empty(), "At least one slot must be provided");
    let mut looks = LOOKS.write().unwrap_or_else(|broken| broken.into_inner());
    for id in ids {
        assert!(looks.insert((*id).into(), look.clone()).is_none(), "Duplicate slot extensions registration for {id}");
    }
}

/// `ICurioSlotExtension.from`, or None for a slot that nobody changes.
pub fn of(id: &str) -> Option<Arc<dyn Look>> {
    LOOKS.read().unwrap_or_else(|broken| broken.into_inner()).get(id).cloned()
}
