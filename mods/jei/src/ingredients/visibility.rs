//! What JEI leaves out: `IngredientBlacklistInternal` and `IngredientVisibility`.
use crate::api::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

/// Whether the player hid an ingredient in edit mode (`EditModeConfig`).
pub type HiddenByPlayer = Arc<dyn Fn(&Context, &TypedIngredient, &Uid, &Uid) -> bool + Send + Sync>;

/// What other mods and the player hide.
#[derive(Default)]
pub struct Visibility {
    removed: RwLock<HashSet<Uid>>,
    hidden: RwLock<HashMap<UidContext, HashSet<Uid>>>,
    by_player: RwLock<Option<HiddenByPlayer>>,
}

impl Visibility {
    /// True when this changed something.
    pub(super) fn set_removed(&self, uid: &Uid, removed: bool) -> bool {
        let mut uids = self.removed.write().unwrap();
        if removed { uids.insert(uid.clone()) } else { uids.remove(uid) }
    }
    pub(super) fn is_removed(&self, uid: &Uid, group: &Uid) -> bool {
        let uids = self.removed.read().unwrap();
        !uids.is_empty() && (uids.contains(uid) || uids.contains(group))
    }
    /// True when this changed something.
    pub(super) fn set_hidden(&self, context: UidContext, uid: Uid, hidden: bool) -> bool {
        let mut all = self.hidden.write().unwrap();
        let uids = all.entry(context).or_default();
        if hidden { uids.insert(uid) } else { uids.remove(&uid) }
    }
    pub(super) fn is_hidden(&self, cx: &Context, ingredient: &TypedIngredient, uid: &Uid, group: &Uid, context: UidContext) -> bool {
        let all = self.hidden.read().unwrap();
        let Some(uids) = all.get(&context).filter(|uids| !uids.is_empty()) else { return false };
        if uids.contains(group) {
            return true;
        }
        match context {
            UidContext::Ingredient => uids.contains(uid),
            UidContext::Recipe => uids.contains(&cx.jei.ingredients().uid(cx.host, ingredient, context)),
        }
    }
    pub(crate) fn ask_player(&self, hidden: HiddenByPlayer) {
        *self.by_player.write().unwrap() = Some(hidden);
    }
    pub(super) fn is_hidden_by_player(&self, cx: &Context, ingredient: &TypedIngredient, uid: &Uid, group: &Uid) -> bool {
        let ask = self.by_player.read().unwrap().clone();
        ask.is_some_and(|ask| ask(cx, ingredient, uid, group))
    }
}
