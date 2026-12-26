//! Ready-made looks: a few effects with values that go well together. On a clip they are ordinary effects that remember
//! which look they came with.
use crate::model::*;

impl Clip {
    /// Put effects at the end of the stack. Those of a look go where the look before was.
    pub fn put_effects(&mut self, new: &[VisualEffect]) {
        let at = if new.iter().any(|e| !e.look.is_empty()) { self.take_look_off() } else { self.effects.len() };
        let free = self.effects.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        self.effects.splice(at..at, new.iter().zip(free..).map(|(e, id)| VisualEffect { id, ..e.clone() }));
    }
    /// Only what came with a look goes. Gives the place where it was, or the end.
    pub fn take_look_off(&mut self) -> usize {
        let at = self.effects.iter().position(|e| !e.look.is_empty());
        self.effects.retain(|e| e.look.is_empty());
        at.unwrap_or(self.effects.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_look_replaces_the_last_and_nothing_else() {
        let own = |key: &str| VisualEffect::new(1, EffectKind::find(key).unwrap());
        let look = |name: &str, keys: &[&str]| keys.iter().map(|k| VisualEffect { look: name.into(), ..own(k) }).collect::<Vec<_>>();
        let has = |c: &Clip| c.effects.iter().map(|e| format!("{} {}", e.kind, e.look).trim().to_string()).collect::<Vec<_>>();
        let mut c = Clip::new(7, Kind::Text(TextStyle::default()), 0, 100);
        c.put_effects(&[own("blur")]);
        c.put_effects(&look("a", &["glow", "grain"]));
        c.put_effects(&[own("shadow")]);
        c.put_effects(&look("b", &["vignette"]));
        assert_eq!(has(&c), ["blur", "vignette b", "shadow"]);
        let ids: std::collections::BTreeSet<Id> = c.effects.iter().map(|e| e.id).collect();
        assert_eq!(ids.len(), 3);
        // the same once more is no change
        let before = c.clone();
        c.put_effects(&look("b", &["vignette"]));
        assert_eq!(c.effects.iter().map(|e| &e.values).collect::<Vec<_>>(), before.effects.iter().map(|e| &e.values).collect::<Vec<_>>());
        assert_eq!(c.take_look_off(), 1);
        assert_eq!(has(&c), ["blur", "shadow"]);
        // projects from before there were looks have no such field, and new ones do not write an empty one
        let text = serde_json::to_string(&c.effects).unwrap();
        assert!(!text.contains("look"));
        assert_eq!(serde_json::from_str::<Vec<VisualEffect>>(&text).unwrap(), c.effects);
    }
}
