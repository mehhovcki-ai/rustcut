//! Both clipboard routes carry controls attached to the effects and their masks as well as the pictures themselves.
use crate::model::*;
use eframe::egui;
use std::collections::BTreeMap;

#[derive(Clone)]
pub(in crate::ui::inspector) struct EffectStack {
    fps: Fps,
    family: Id,
    effects: Vec<VisualEffect>,
    drives: Vec<Drive>,
}

fn effect(address: &Address) -> Option<Id> {
    match address {
        Address::Effect(id, ..) | Address::Mask((id, _), ..) if *id != MATERIAL && *id != TRANS => Some(*id),
        _ => None,
    }
}

/// A link between two copied effects must point to the second copy, even on a clip that has its own effects.
fn remap(address: &mut Address, ids: &BTreeMap<Id, Id>) -> bool {
    let Some(old) = effect(address) else { return true };
    let Some(&new) = ids.get(&old) else { return false };
    if let Address::Effect(id, ..) | Address::Mask((id, _), ..) = address {
        *id = new;
    }
    true
}

/// A control that used its own picture or sound should follow the receiving clip.
pub(super) fn redirect(source: &mut Source, from: Id, to: Id) {
    match source {
        Source::Value(family, _) | Source::Sound { hear: Hear::Clip(family), .. } | Source::Beat { hear: Hear::Clip(family), .. }
            if *family == from =>
        {
            *family = to;
        }
        _ => {}
    }
}

impl EffectStack {
    pub(in crate::ui::inspector) fn key() -> egui::Id {
        egui::Id::unique("copied effects")
    }

    pub(in crate::ui::inspector) fn copy(from: &Clip, p: &Project) -> Self {
        let here = |d: &&Drive| effect(&d.what).is_some_and(|id| from.effects.iter().any(|e| e.id == id));
        Self {
            fps: p.fps,
            family: from.family(),
            effects: from.effects.clone(),
            drives: from.drives.iter().filter(here).cloned().collect(),
        }
    }

    /// Like Project::cut_loose for the clip clipboard. Formulas and links within this clip remain useful.
    pub(super) fn detach(&mut self) {
        self.drives.retain_mut(|d| {
            match &mut d.by {
                Source::Value(family, _) => return *family == self.family,
                Source::Sound { hear, .. } | Source::Beat { hear, .. } if *hear != Hear::Clip(self.family) => *hear = Hear::Mix,
                _ => {}
            }
            true
        });
    }

    pub(in crate::ui::inspector) fn append(&self, c: &mut Clip, p: &Project) -> bool {
        // Never split a stack from its masks or controls to fill the last few slots.
        if !c.room_for_effects(self.effects.len()) {
            return false;
        }
        self.apply(c, p, true);
        true
    }

    pub(super) fn replace(&self, c: &mut Clip, p: &Project) {
        c.effects.clear();
        // The new effects can have the same numbers as unrelated ones they replaced.
        c.drives.retain(|d| effect(&d.what).is_none());
        self.apply(c, p, false);
    }

    fn apply(&self, c: &mut Clip, p: &Project, append: bool) {
        let first = c.effects.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        let mut ids = BTreeMap::new();
        for (i, mut e) in self.effects.iter().cloned().enumerate() {
            let id = if append { first + i as Id } else { e.id };
            ids.insert(e.id, id);
            e.id = id;
            if self.fps != p.fps {
                let ratio = p.fps.f64() / self.fps.f64();
                for a in e.values.values_mut().flatten().chain(e.masks.iter_mut().flat_map(|m| m.anims_mut())) {
                    a.keys.iter_mut().for_each(|k| k.t = (k.t as f64 * ratio).round() as i64);
                    a.keys.dedup_by_key(|k| k.t);
                }
            }
            c.effects.push(e);
        }
        for mut d in self.drives.iter().cloned() {
            if !remap(&mut d.what, &ids) {
                continue;
            }
            if let Source::Value(family, address) = &mut d.by
                && *family == self.family
                && !remap(address, &ids)
            {
                continue;
            }
            redirect(&mut d.by, self.family, c.family());
            c.drives.push(d);
        }
    }
}
