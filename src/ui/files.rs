use crate::model::Project;
use crate::ui::{Ask, Editor};
use std::path::Path;

impl Editor {
    pub fn new_project(&mut self) {
        self.replace_project(Project::default(), None);
    }

    pub fn open(&mut self, path: &Path) {
        match Project::load(path) {
            Ok(p) => {
                self.replace_project(p, Some(path.to_path_buf()));
                self.remember(path);
            }
            Err(e) => self.complain(e),
        }
    }

    pub fn save(&mut self) {
        match self.path.clone() {
            Some(p) => self.save_to(&p),
            None => self.ask(Ask::SaveAs),
        }
    }

    pub fn save_to(&mut self, path: &Path) {
        let path = path.with_extension("rustcut");
        match self.p.save(&path) {
            Ok(()) => {
                self.saved = self.p.clone();
                self.path = Some(path.clone());
                self.remember(&path);
                self.say("saved");
            }
            Err(e) => self.complain(e),
        }
    }

    fn remember(&mut self, path: &Path) {
        self.settings.recent.retain(|p| p != path);
        self.settings.recent.insert(0, path.to_path_buf());
        self.settings.recent.truncate(10);
        self.settings.save();
    }
}
