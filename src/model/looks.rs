//! Ready-made looks: a few effects with values that go well together. On a clip they are ordinary effects that remember
//! which look they came with.
use crate::model::*;
use std::borrow::Cow;

/// one entry of the table
pub struct Look {
    /// saved in projects, never changes
    pub key: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    /// what else people call it
    pub search: &'static str,
    /// `EffectKind::key`, and what differs from its defaults by `Value::key`. A colour is r g b.
    pub effects: &'static [(&'static str, &'static [(&'static str, &'static [f32])])],
}

const BW: &str = "Black and white";
const FILM: &str = "Film";
const COLOUR: &str = "Colour";
const MOOD: &str = "Mood";
const FUN: &str = "Fun";

impl Look {
    /// in the order the library shows them, groups stay together
    pub const ALL: &'static [Look] = &[
        Look {
            key: "bw",
            name: "Black and white",
            group: BW,
            search: "b&w bw monochrome mono grey gray greyscale grayscale no colour color desaturate classic",
            effects: &[("colour", &[("saturation", &[-1.0]), ("contrast", &[0.2])])],
        },
        Look {
            key: "silver",
            name: "Silver",
            group: BW,
            search: "b&w bw monochrome mono grey gray bright soft portrait wedding fashion light",
            effects: &[
                (
                    "colour",
                    &[
                        ("exposure", &[0.45]),
                        ("saturation", &[-1.0]),
                        ("shadows", &[0.5]),
                        ("fade", &[0.12]),
                        ("tone_dark", &[0.6]),
                        ("dark", &[0.1, 0.13, 0.18]),
                        ("tone_light", &[0.35]),
                        ("light", &[0.93, 0.97, 1.0]),
                    ],
                ),
                ("glow", &[("amount", &[0.35]), ("above", &[0.6])]),
            ],
        },
        Look {
            key: "noir",
            name: "Noir",
            group: BW,
            search: "b&w bw monochrome mono dark crime detective shadow contrast dramatic 40s cinema movie",
            effects: &[
                ("colour", &[("shadows", &[0.25]), ("saturation", &[-1.0]), ("contrast", &[0.8])]),
                ("vignette", &[("amount", &[0.8]), ("size", &[0.45])]),
                ("grain", &[("amount", &[0.25]), ("colour", &[0.0])]),
            ],
        },
        Look {
            key: "old_photo",
            name: "Old photo",
            group: BW,
            search: "sepia brown vintage retro antique western history nostalgia 1900 album",
            effects: &[
                (
                    "colour",
                    &[
                        ("saturation", &[-1.0]),
                        ("contrast", &[0.1]),
                        ("fade", &[0.2]),
                        ("tone_dark", &[1.0]),
                        ("dark", &[0.19, 0.08, 0.03]),
                        ("tone_light", &[1.0]),
                        ("light", &[1.0, 0.87, 0.67]),
                    ],
                ),
                ("vignette", &[("amount", &[0.4]), ("size", &[0.55]), ("colour", &[0.12, 0.05, 0.01])]),
                ("grain", &[("amount", &[0.2]), ("colour", &[0.0])]),
            ],
        },
        Look {
            key: "old_film",
            name: "Old film",
            group: FILM,
            search: "silent movie b&w vintage retro cinema 20s 30s chaplin projector antique black white",
            effects: &[
                ("blur", &[("radius", &[0.0025])]),
                (
                    "colour",
                    &[
                        ("exposure", &[0.2]),
                        ("saturation", &[-1.0]),
                        ("contrast", &[0.55]),
                        ("tone_dark", &[0.5]),
                        ("dark", &[0.09, 0.07, 0.05]),
                        ("tone_light", &[0.8]),
                        ("light", &[0.96, 0.93, 0.84]),
                    ],
                ),
                ("vignette", &[("amount", &[0.8]), ("soft", &[0.5]), ("round", &[0.7])]),
                ("grain", &[("amount", &[0.5]), ("size", &[2.0]), ("colour", &[0.0])]),
            ],
        },
        Look {
            key: "faded",
            name: "Faded",
            group: FILM,
            search: "washed out vintage retro nostalgia old analog film wash pale 90s",
            effects: &[(
                "colour",
                &[("contrast", &[-0.1]), ("saturation", &[-0.3]), ("fade", &[0.6]), ("tone_light", &[0.35]), ("light", &[1.0, 0.94, 0.84])],
            )],
        },
        Look {
            key: "matte",
            name: "Matte",
            group: FILM,
            search: "cinema cinematic movie film indie modern flat blacks instagram",
            effects: &[
                (
                    "colour",
                    &[
                        ("contrast", &[0.45]),
                        ("highlights", &[-0.4]),
                        ("saturation", &[-0.12]),
                        ("fade", &[0.55]),
                        ("tone_dark", &[0.35]),
                        ("dark", &[0.13, 0.17, 0.24]),
                    ],
                ),
                ("grain", &[("amount", &[0.15])]),
            ],
        },
        Look {
            key: "seventies",
            name: "Seventies",
            group: FILM,
            search: "70s 60s vintage retro super 8 analog warm yellow kodak summer nostalgia",
            effects: &[
                (
                    "colour",
                    &[
                        ("saturation", &[-0.1]),
                        ("temperature", &[0.45]),
                        ("fade", &[0.4]),
                        ("tone_dark", &[0.55]),
                        ("dark", &[0.3, 0.12, 0.08]),
                        ("tone_light", &[0.45]),
                        ("light", &[1.0, 0.86, 0.52]),
                    ],
                ),
                ("vignette", &[("amount", &[0.35])]),
                ("grain", &[("amount", &[0.4]), ("size", &[1.6])]),
            ],
        },
        Look {
            key: "instant",
            name: "Instant photo",
            group: FILM,
            search: "polaroid vintage retro analog camera 80s lomo square print",
            effects: &[
                (
                    "colour",
                    &[
                        ("exposure", &[0.2]),
                        ("contrast", &[0.2]),
                        ("saturation", &[-0.25]),
                        ("fade", &[0.35]),
                        ("tone_dark", &[0.55]),
                        ("dark", &[0.06, 0.2, 0.3]),
                        ("tone_light", &[0.45]),
                        ("light", &[1.0, 0.95, 0.72]),
                    ],
                ),
                ("blur", &[("radius", &[0.002])]),
                ("vignette", &[("amount", &[0.45]), ("size", &[0.55]), ("round", &[0.0])]),
            ],
        },
        Look {
            key: "cross",
            name: "Cross process",
            group: FILM,
            search: "lomo analog slide xpro green yellow blue retro fashion music video",
            effects: &[(
                "colour",
                &[
                    ("contrast", &[0.5]),
                    ("shadows", &[0.2]),
                    ("saturation", &[0.2]),
                    ("tone_dark", &[0.45]),
                    ("dark", &[0.05, 0.05, 0.38]),
                    ("tone_light", &[0.35]),
                    ("light", &[0.95, 1.0, 0.5]),
                ],
            )],
        },
        Look {
            key: "bleach",
            name: "Bleach",
            group: FILM,
            search: "bleach bypass war gritty silver harsh steel cinema cinematic movie desaturated action",
            effects: &[
                (
                    "colour",
                    &[
                        ("contrast", &[0.75]),
                        ("highlights", &[0.2]),
                        ("shadows", &[0.3]),
                        ("saturation", &[-0.65]),
                        ("temperature", &[-0.08]),
                    ],
                ),
                ("grain", &[("amount", &[0.3]), ("colour", &[0.0])]),
            ],
        },
        Look {
            key: "teal_orange",
            name: "Teal and orange",
            group: COLOUR,
            search: "cinema cinematic movie blockbuster hollywood film blue skin action travel",
            effects: &[(
                "colour",
                &[
                    ("contrast", &[0.3]),
                    ("shadows", &[0.15]),
                    ("vibrance", &[0.35]),
                    ("temperature", &[0.08]),
                    ("tone_dark", &[0.5]),
                    ("dark", &[0.0, 0.22, 0.27]),
                    ("tone_light", &[0.4]),
                    ("light", &[1.0, 0.72, 0.42]),
                ],
            )],
        },
        Look {
            key: "vivid",
            name: "Vivid",
            group: COLOUR,
            search: "colourful colorful saturated bright pop comic strong travel food nature landscape punch",
            effects: &[("colour", &[("contrast", &[0.25]), ("shadows", &[0.15]), ("saturation", &[0.2]), ("vibrance", &[0.8])])],
        },
        Look {
            key: "warm",
            name: "Warm",
            group: COLOUR,
            search: "cosy cozy autumn yellow orange sun friendly temperature",
            effects: &[("colour", &[("temperature", &[0.45]), ("vibrance", &[0.2])])],
        },
        Look {
            key: "golden",
            name: "Golden hour",
            group: COLOUR,
            search: "sunset sunrise sun warm evening glow summer beach orange romantic wedding",
            effects: &[
                (
                    "colour",
                    &[
                        ("exposure", &[0.1]),
                        ("shadows", &[0.2]),
                        ("temperature", &[0.55]),
                        ("vibrance", &[0.2]),
                        ("tone_light", &[0.5]),
                        ("light", &[1.0, 0.74, 0.36]),
                        ("tone_dark", &[0.3]),
                        ("dark", &[0.34, 0.12, 0.12]),
                    ],
                ),
                ("glow", &[("amount", &[0.4]), ("radius", &[0.2]), ("above", &[0.6]), ("tint", &[1.0, 0.72, 0.4])]),
            ],
        },
        Look {
            key: "cold",
            name: "Cold",
            group: COLOUR,
            search: "cool blue temperature clean tech ice",
            effects: &[(
                "colour",
                &[
                    ("contrast", &[0.15]),
                    ("saturation", &[-0.15]),
                    ("temperature", &[-0.65]),
                    ("tone_light", &[0.35]),
                    ("light", &[0.82, 0.92, 1.0]),
                ],
            )],
        },
        Look {
            key: "winter",
            name: "Winter",
            group: COLOUR,
            search: "snow frost ice pale white cold christmas bright",
            effects: &[(
                "colour",
                &[
                    ("exposure", &[0.6]),
                    ("contrast", &[-0.1]),
                    ("highlights", &[0.3]),
                    ("shadows", &[0.4]),
                    ("saturation", &[-0.6]),
                    ("temperature", &[-0.3]),
                    ("tone_dark", &[0.35]),
                    ("dark", &[0.32, 0.42, 0.55]),
                    ("tone_light", &[0.4]),
                    ("light", &[0.92, 0.96, 1.0]),
                ],
            )],
        },
        Look {
            key: "pastel",
            name: "Soft pastel",
            group: COLOUR,
            search: "light airy pink cute spring soft kawaii beauty baby wedding",
            effects: &[(
                "colour",
                &[
                    ("exposure", &[0.8]),
                    ("contrast", &[-0.3]),
                    ("shadows", &[0.5]),
                    ("saturation", &[0.2]),
                    ("tone_dark", &[0.45]),
                    ("dark", &[0.52, 0.42, 0.64]),
                    ("tone_light", &[0.35]),
                    ("light", &[1.0, 0.92, 0.93]),
                ],
            )],
        },
        Look {
            key: "night",
            name: "Night",
            group: MOOD,
            search: "day for night dark blue evening american",
            effects: &[
                (
                    "colour",
                    &[
                        ("exposure", &[-1.4]),
                        ("contrast", &[0.1]),
                        ("highlights", &[-0.6]),
                        ("shadows", &[0.3]),
                        ("saturation", &[-0.4]),
                        ("temperature", &[-0.6]),
                        ("tone_dark", &[0.7]),
                        ("dark", &[0.02, 0.04, 0.13]),
                        ("tone_light", &[0.6]),
                        ("light", &[0.42, 0.58, 0.92]),
                    ],
                ),
                ("vignette", &[("amount", &[0.5])]),
            ],
        },
        Look {
            key: "moonlight",
            name: "Moonlight",
            group: MOOD,
            search: "night blue silver romantic ghost pale mystery",
            effects: &[
                (
                    "colour",
                    &[
                        ("exposure", &[-0.5]),
                        ("contrast", &[0.3]),
                        ("saturation", &[-0.85]),
                        ("tone_dark", &[0.85]),
                        ("dark", &[0.02, 0.05, 0.17]),
                        ("tone_light", &[0.8]),
                        ("light", &[0.7, 0.86, 1.0]),
                    ],
                ),
                ("glow", &[("amount", &[0.6]), ("radius", &[0.15]), ("above", &[0.5]), ("tint", &[0.7, 0.85, 1.0])]),
            ],
        },
        Look {
            key: "dream",
            name: "Dream",
            group: MOOD,
            search: "dreamy soft glow haze memory flashback romantic fairy heaven blur",
            effects: &[
                (
                    "colour",
                    &[("contrast", &[-0.2]), ("shadows", &[0.2]), ("fade", &[0.2]), ("tone_light", &[0.35]), ("light", &[1.0, 0.86, 0.92])],
                ),
                ("glow", &[("amount", &[1.0]), ("radius", &[0.16]), ("above", &[0.5]), ("tint", &[1.0, 0.9, 0.95])]),
            ],
        },
        Look {
            key: "horror",
            name: "Horror",
            group: MOOD,
            search: "scary dark green zombie creepy halloween thriller sick ghost",
            effects: &[
                (
                    "colour",
                    &[
                        ("exposure", &[-0.3]),
                        ("contrast", &[0.4]),
                        ("saturation", &[-0.5]),
                        ("tint", &[-0.35]),
                        ("tone_dark", &[0.5]),
                        ("dark", &[0.02, 0.09, 0.05]),
                        ("tone_light", &[0.45]),
                        ("light", &[0.72, 0.86, 0.55]),
                    ],
                ),
                ("vignette", &[("amount", &[0.85]), ("size", &[0.4])]),
                ("grain", &[("amount", &[0.3])]),
            ],
        },
        Look {
            key: "neon",
            name: "Neon",
            group: MOOD,
            search: "cyberpunk synthwave night city purple pink club party music gaming 80s vaporwave",
            effects: &[
                (
                    "colour",
                    &[
                        ("exposure", &[-0.3]),
                        ("contrast", &[0.45]),
                        ("shadows", &[0.2]),
                        ("saturation", &[0.2]),
                        ("tone_dark", &[0.75]),
                        ("dark", &[0.07, 0.04, 0.32]),
                        ("tone_light", &[0.5]),
                        ("light", &[1.0, 0.38, 0.78]),
                    ],
                ),
                ("glow", &[("amount", &[0.6]), ("radius", &[0.1]), ("above", &[0.5]), ("tint", &[1.0, 0.45, 0.9])]),
            ],
        },
        Look {
            key: "two_colours",
            name: "Two colours",
            group: FUN,
            search: "duotone two colors colour poster spotify gradient map music cover",
            effects: &[(
                "colour",
                &[
                    ("saturation", &[-1.0]),
                    ("contrast", &[0.35]),
                    ("tone_dark", &[1.0]),
                    ("dark", &[0.22, 0.03, 0.45]),
                    ("tone_light", &[1.0]),
                    ("light", &[1.0, 0.78, 0.28]),
                ],
            )],
        },
        Look {
            key: "negative",
            name: "Negative",
            group: FUN,
            search: "invert inverted x-ray xray reverse opposite",
            effects: &[("colour", &[("negative", &[1.0])])],
        },
        Look {
            key: "vhs",
            name: "VHS",
            group: FUN,
            search: "tape retro vintage 80s 90s camcorder home video analog old tv vcr",
            effects: &[
                ("blur", &[("radius", &[0.004])]),
                ("rgb_split", &[("distance", &[0.006])]),
                (
                    "colour",
                    &[("contrast", &[0.1]), ("saturation", &[0.35]), ("fade", &[0.45]), ("tone_dark", &[0.3]), ("dark", &[0.12, 0.1, 0.3])],
                ),
                ("grain", &[("amount", &[0.4]), ("size", &[2.5]), ("colour", &[0.8])]),
            ],
        },
        Look {
            key: "glasses",
            name: "3D glasses",
            group: FUN,
            search: "red blue anaglyph retro cyan glitch",
            effects: &[("colour", &[("saturation", &[-0.7]), ("contrast", &[0.2])]), ("rgb_split", &[("distance", &[0.014])])],
        },
        Look {
            key: "game",
            name: "Old game",
            group: FUN,
            search: "8 bit pixel retro arcade console video game gaming mosaic",
            effects: &[
                ("colour", &[("contrast", &[0.5]), ("shadows", &[0.3]), ("saturation", &[0.5])]),
                ("pixelate", &[("size", &[0.016])]),
            ],
        },
    ];

    pub fn effects(&self) -> Vec<VisualEffect> {
        let effect = |(id, (kind, values)): (Id, &(&str, &[(&str, &[f32])]))| {
            let kind = EffectKind::find(kind)?;
            let mut e = VisualEffect { look: self.key.into(), ..VisualEffect::new(id, kind) };
            for (key, parts) in *values {
                let v = kind.values().find(|v| v.key == *key)?;
                for (i, x) in parts.iter().enumerate() {
                    e.anim(v, i as u8)?.v = *x;
                }
            }
            Some(e)
        };
        (1..).zip(self.effects).filter_map(effect).collect()
    }
    /// every word has to be somewhere in the name, the group or what else people call it
    pub fn found(words: &str, group: &str) -> impl Iterator<Item = &'static Look> {
        let fits = move |l: &&Look| (group.is_empty() || l.group == group) && crate::lang::fits(words, &[l.name, l.group, l.search]);
        Look::ALL.iter().filter(fits)
    }
}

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
    /// `Look::key` of what it has on
    pub fn look(&self) -> Option<&str> {
        self.effects.iter().map(|e| e.look.as_str()).find(|l| !l.is_empty())
    }
    /// An adjustment layer with these effects, five seconds long. Whoever puts it somewhere gives it an id and a place.
    pub fn layer(fps: Fps, effects: &[VisualEffect]) -> Clip {
        let mut c = Clip::new(0, Kind::Adjust, 0, (fps.f64() * 5.0).round() as i64);
        c.put_effects(effects);
        c
    }
    /// Its effects for people: "Glow", or "Glow +2" with two more. A look is one of them, however many it is made of.
    pub fn effects_called(&self) -> Option<Cow<'_, str>> {
        let (mut all, mut looks) = (Vec::<Cow<str>>::new(), false);
        for e in &self.effects {
            if e.look.is_empty() {
                all.extend(e.kind().map(|k| t!(k.name).into()));
            } else if !std::mem::replace(&mut looks, true) {
                let ready = Look::ALL.iter().find(|l| l.key == e.look).map(|l| t!(l.name));
                // those of the user have their own name behind the first word
                let own = || e.look.strip_prefix("saved ").or(e.look.strip_prefix("lut ")).unwrap_or(&e.look);
                all.push(ready.unwrap_or_else(own).into());
            }
        }
        let first = all.first()?.clone();
        Some(if all.len() > 1 { format!("{first} +{}", all.len() - 1).into() } else { first })
    }
    fn look_mixes(&self) -> Vec<Slot> {
        self.effects.iter().filter(|e| !e.look.is_empty()).filter_map(|e| e.slot(MIX.key, 0)).collect()
    }
    /// how much of its look is seen at frame `t`, 0 to 1
    pub fn look_strength(&self, t: i64) -> Option<f32> {
        self.look_mixes().first().map(|s| self.get(*s, t as f64))
    }
    pub fn set_look_strength(&mut self, t: i64, v: f32) {
        for s in self.look_mixes() {
            if let Some(a) = self.anim_mut(s) {
                a.set(t, v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_only_use_what_there_is() {
        let mut keys = std::collections::BTreeSet::new();
        for l in Look::ALL {
            assert!(keys.insert(l.key), "{} is there twice", l.key);
            let made = l.effects();
            assert_eq!(made.len(), l.effects.len(), "{} names something that does not exist", l.key);
            for (e, (_, values)) in made.iter().zip(l.effects) {
                assert_eq!(e.values.len(), values.len(), "{} sets something twice", l.key);
                for (key, parts) in *values {
                    let v = e.kind().unwrap().values.iter().find(|v| v.key == *key).expect("the strength is not for looks to set");
                    let want = if v.kind == ValueKind::Colour { 3 } else { v.parts() as usize };
                    assert_eq!(parts.len(), want, "{} {key}", l.key);
                    assert!(parts.iter().all(|x| (v.min..=v.max).contains(x)), "{} {key} goes too far", l.key);
                    assert!(*parts != &v.default[..want], "{} sets {key} to what it is anyway", l.key);
                }
            }
        }
    }

    #[test]
    fn looks_are_found_by_what_people_call_them() {
        let first = |w: &str| Look::found(w, "").next().map(|l| l.key);
        for (w, key) in [
            ("black and white", "bw"),
            ("B&W", "bw"),
            ("monochrome", "bw"),
            ("gray", "bw"),
            ("sepia", "old_photo"),
            ("invert", "negative"),
            ("cyberpunk", "neon"),
            ("sunset", "golden"),
            ("polaroid", "instant"),
            ("80s tape", "vhs"),
            ("hollywood", "teal_orange"),
        ] {
            assert_eq!(first(w), Some(key), "{w}");
        }
        for w in ["retro", "cinema", "vintage", "film", "blue"] {
            assert!(Look::found(w, "").count() > 2, "{w}");
        }
        assert!(Look::found("retro", COLOUR).next().is_none() && first("submarine").is_none());
    }

    #[test]
    fn an_adjustment_layer_is_called_like_what_it_does() {
        let p = Project::default();
        let kind = |key: &str| EffectKind::find(key).unwrap();
        let look = |key: &str| Look::ALL.iter().find(|l| l.key == key).unwrap().effects();
        let mut c = Clip::new(7, Kind::Adjust, 0, 100);
        assert_eq!(p.shown(&c), "Adjustment layer");
        c.add_effect(kind("blur"));
        assert_eq!(p.shown(&c), "Gaussian blur");
        c.add_effect(kind("glow"));
        c.add_effect(kind("grain"));
        assert_eq!(p.shown(&c), "Gaussian blur +2");
        // a look has several effects and is one thing
        c.effects = look("noir");
        assert!(c.effects.len() > 1 && p.shown(&c) == "Noir");
        c.add_effect(kind("blur"));
        assert_eq!(p.shown(&c), "Noir +1");
        for look in ["saved My look", "lut My look"] {
            c.effects = vec![VisualEffect { look: look.into(), ..VisualEffect::new(1, kind("colour")) }];
            assert_eq!(p.shown(&c), "My look");
        }
        c.name = "Dream".into();
        assert_eq!(p.shown(&c), "Dream");
        // formulas find clips by this name, it is the same as ever
        c.name.clear();
        assert_eq!(p.called(&c), "Adjustment layer");
    }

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
        assert_eq!(c.look(), Some("b"));
        c.set_look_strength(0, 0.4);
        assert_eq!((c.look_strength(0), c.effects_at(0.0).iter().map(|e| e.mix).collect::<Vec<_>>()), (Some(0.4), vec![1.0, 0.4, 1.0]));
        assert_eq!(c.take_look_off(), 1);
        assert_eq!(has(&c), ["blur", "shadow"]);
        assert_eq!((c.look(), c.look_strength(0)), (None, None));
        // projects from before there were looks have no such field, and new ones do not write an empty one
        let text = serde_json::to_string(&c.effects).unwrap();
        assert!(!text.contains("look"));
        assert_eq!(serde_json::from_str::<Vec<VisualEffect>>(&text).unwrap(), c.effects);
    }
}
