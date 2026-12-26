//! Whose sound it is and what they ask for. It stays with the file in the project, so the credits are still known next year.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Licence {
    /// CC0: anything, without a word
    Zero,
    /// CC BY: anything, when the author is named
    By,
    /// CC BY-NC: the same, but not where money is earned
    ByNc,
    /// one of 2005 that is not given out any more, about like the one before
    Sampling,
}

impl Licence {
    // stays English
    const ALL: [(Licence, &'static str, &'static str, &'static str); 4] = [
        (Licence::Zero, "CC0", "publicdomain/zero", "Creative Commons 0"),
        (Licence::By, "CC BY", "licenses/by", "Attribution"),
        (Licence::ByNc, "CC BY-NC", "licenses/by-nc", "Attribution NonCommercial"),
        (Licence::Sampling, "Sampling+", "licenses/sampling+", "Sampling+"),
    ];

    /// From its address at Creative Commons, or from its name as Freesound writes it. With its version, "" when that is not said.
    pub fn read(s: &str) -> Option<(Licence, String)> {
        let s = s.trim();
        if let Some(l) = Licence::ALL.iter().find(|l| l.3.eq_ignore_ascii_case(s)) {
            return Some((l.0, String::new()));
        }
        let path = s.split_once("://")?.1;
        let path = path.strip_prefix("www.").unwrap_or(path).strip_prefix("creativecommons.org/")?;
        let (kind, version) = path.trim_end_matches('/').rsplit_once('/')?;
        let l = Licence::ALL.iter().find(|l| l.2 == kind)?;
        is_version(version).then(|| (l.0, version.to_string()))
    }
    /// may it be in a video that earns money?
    pub fn sells(self) -> bool {
        matches!(self, Licence::Zero | Licence::By)
    }
    /// in a few words, for a list
    pub fn short(self) -> &'static str {
        match self {
            Licence::Zero => "No credit needed",
            Licence::By => "Credit needed",
            Licence::ByNc => "Non-commercial",
            Licence::Sampling => "Sampling+",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Licence::Zero => "Use it for anything, nobody has to be named",
            Licence::By => "Use it in any video, also one that earns money, and name the author in its description",
            Licence::ByNc => "Only for videos that earn no money, also not with ads. Name the author in the description",
            Licence::Sampling => {
                "An old licence: not in advertising, and better not where money is earned. Name the author in the description"
            }
        }
    }
}

fn is_version(v: &str) -> bool {
    v.len() <= 4 && v.starts_with(|c: char| c.is_ascii_digit()) && v.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// A name that a stranger wrote, as one line that can not turn around what stands next to it.
pub fn one_line(s: &str, most: usize) -> String {
    let odd =
        |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let s: String = s.chars().take(most * 4).map(|c| if odd(c) { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.chars().take(most).collect::<String>().trim_end().to_string()
}

/// a sound of freesound.org
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Credit {
    /// its number there
    pub id: u64,
    pub name: String,
    pub by: String,
    pub licence: Licence,
    #[serde(default)]
    pub version: String,
}

impl Credit {
    /// Its page. Made of the number, so nobody can put another address into a project.
    pub fn link(&self) -> String {
        format!("https://freesound.org/s/{}/", self.id)
    }
    /// "CC BY 4.0"
    pub fn licence_name(&self) -> String {
        let name = Licence::ALL.iter().find(|l| l.0 == self.licence).map_or("", |l| l.1);
        format!("{name} {}", self.version).trim_end().to_string()
    }
    /// a line for the description of a video
    // stays English, it is for whoever reads the description
    pub fn line(&self) -> String {
        let mut s = format!("\"{}\" by {}, {}, {}", self.name, self.by, self.link(), self.licence_name());
        if !self.version.is_empty() {
            let path = Licence::ALL.iter().find(|l| l.0 == self.licence).map_or("", |l| l.2);
            s += &format!(", https://creativecommons.org/{path}/{}/", self.version);
        }
        // YouTube refuses a description with one of these in it
        s.replace(['<', '>'], "")
    }
    pub(super) fn tidy(&mut self) {
        (self.name, self.by) = (one_line(&self.name, 200), one_line(&self.by, 100));
        if !is_version(&self.version) {
            self.version.clear();
        }
    }
}

/// what goes into the description of the video
// stays English
pub fn credit_text(all: &[&Credit]) -> String {
    std::iter::once("Sounds from Freesound:".to_string()).chain(all.iter().map(|c| c.line())).collect::<Vec<_>>().join("\n")
}

impl Project {
    /// Who has to be named for this timeline and all that lie in it, each sound once. What is switched off is not in the video,
    /// what is only muted may be back in a minute and counts.
    pub fn credits(&self, line: Id) -> Vec<&Credit> {
        let (mut seen, mut todo, mut out) = (BTreeSet::from([line]), vec![line], Vec::<&Credit>::new());
        while let Some(id) = todo.pop() {
            let closed = || self.media(id).and_then(|m| m.line.as_ref()).map(|l| &l.0.tracks);
            let Some(tracks) = (if id == self.open { Some(&self.tracks) } else { closed() }) else { continue };
            for id in tracks.iter().flat_map(|t| &t.clips).filter(|c| !c.off).filter_map(|c| c.media()) {
                let Some(m) = self.media(id).filter(|_| seen.insert(id)) else { continue };
                if m.is_line() {
                    todo.push(id);
                }
                out.extend(m.credit.iter().filter(|c| c.licence != Licence::Zero && !out.iter().any(|o| o.id == c.id)).collect::<Vec<_>>());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn credit(id: u64, licence: Licence) -> Credit {
        Credit { id, name: format!("Sound {id}"), by: "alice".into(), licence, version: "4.0".into() }
    }
    fn sound(id: Id, c: Option<Credit>) -> Media {
        Media {
            id,
            name: format!("{id}.ogg"),
            path: format!("/none/{id}.ogg").into(),
            dur: 2.0,
            audio: true,
            credit: c,
            ..Default::default()
        }
    }

    #[test]
    fn licences_are_understood() {
        for (said, want) in [
            ("https://creativecommons.org/publicdomain/zero/1.0/", Some((Licence::Zero, "1.0"))),
            ("http://creativecommons.org/licenses/by/3.0/", Some((Licence::By, "3.0"))),
            ("https://creativecommons.org/licenses/by-nc/4.0/", Some((Licence::ByNc, "4.0"))),
            ("http://creativecommons.org/licenses/sampling+/1.0/", Some((Licence::Sampling, "1.0"))),
            ("Creative Commons 0", Some((Licence::Zero, ""))),
            ("Attribution", Some((Licence::By, ""))),
            ("Attribution NonCommercial", Some((Licence::ByNc, ""))),
            // what nobody knows is not taken for something free
            ("https://creativecommons.org/licenses/by-nd/4.0/", None),
            ("https://creativecommons.org.example.net/licenses/by/4.0/", None),
            ("https://creativecommons.org/licenses/by/4.0\n/", None),
            ("https://creativecommons.org/licenses/by/", None),
            ("", None),
        ] {
            assert_eq!(Licence::read(said), want.map(|(l, v)| (l, v.to_string())), "{said}");
        }
    }

    #[test]
    fn only_what_is_in_the_video_is_credited() {
        let mut p = Project { magnetic: false, ..Default::default() };
        // on the timeline twice, free, only in the library, switched off, not from there
        p.media = vec![
            sound(1, Some(credit(11, Licence::By))),
            sound(2, Some(credit(12, Licence::Zero))),
            sound(3, Some(credit(13, Licence::By))),
            sound(4, Some(credit(14, Licence::ByNc))),
            sound(5, None),
        ];
        p.next_id = 100;
        for (n, m) in [1, 1, 2, 4, 5].into_iter().enumerate() {
            let (kind, c) = p.clip_from(m, n as i64 * 100).unwrap();
            p.place(kind, c);
        }
        let ids = |p: &Project, line| p.credits(line).iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(ids(&p, 0), [11, 14]);
        p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| c.media() == Some(4)).for_each(|c| c.off = true);
        assert_eq!(ids(&p, 0), [11]);
        // in a compound clip it is still heard, whether that one is open or not
        let first: BTreeSet<Id> = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.media() == Some(1)).map(|c| c.id).collect();
        p.make_compound(&first).unwrap();
        let main = p.open;
        assert_eq!(ids(&p, main), [11]);
        let inner = p.media.iter().find(|m| m.is_line() && m.id != main).unwrap().id;
        p.open_line(inner);
        assert_eq!((ids(&p, main), ids(&p, inner)), (vec![11], vec![11]));
        assert_eq!(ids(&p, 999), [0; 0]);
    }

    #[test]
    fn the_text_can_be_pasted() {
        let mut c = credit(5, Licence::By);
        c.name = "a <b>\n\u{202e}c".into();
        c.tidy();
        assert_eq!(
            credit_text(&[&c, &Credit { version: String::new(), ..credit(6, Licence::ByNc) }]),
            "Sounds from Freesound:\n\
             \"a b c\" by alice, https://freesound.org/s/5/, CC BY 4.0, https://creativecommons.org/licenses/by/4.0/\n\
             \"Sound 6\" by alice, https://freesound.org/s/6/, CC BY-NC"
        );
    }

    #[test]
    fn credits_are_saved_and_an_older_rustcut_does_not_lose_them() {
        let d = crate::media::tests::dir("credits");
        let f = d.join("p.rustcut");
        for (licence, version) in [(Licence::Zero, 1), (Licence::By, VERSION), (Licence::ByNc, VERSION)] {
            let mut p = Project { next_id: 5, ..Default::default() };
            let bad = Credit { name: "x".repeat(5000), version: "4.0/../..".into(), ..credit(7, licence) };
            p.media = vec![sound(1, Some(credit(7, licence))), sound(2, Some(bad)), sound(3, None)];
            p.save(&f).unwrap();
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&std::fs::read(&f).unwrap()).unwrap()["version"], version);
            let q = Project::load(&f).unwrap();
            assert_eq!(q.media[0], p.media[0]);
            let tidy = q.media[1].credit.as_ref().unwrap();
            assert_eq!((tidy.name.len(), tidy.version.as_str()), (200, ""));
        }
        crate::media::tests::clear(&d);
    }
}
