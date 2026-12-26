use crate::model::*;
use crate::ui::files;
use crate::ui::tracing::Then;
use crate::ui::workspace::Panel;
use crate::ui::{Ask, Editor, keys, theme};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Everything the editor can do by key, menu or button. One list, so all of it can be rebound.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Action {
    New,
    Templates,
    Open,
    Projects,
    Save,
    SaveAs,
    SaveTemplate,
    Import,
    ImportCaptions,
    Export,
    Settings,
    Search,
    Tutorial,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PasteSettings,
    Duplicate,
    SelectAll,
    SelectAfter,
    SelectBefore,
    SelectAfterHere,
    SelectBeforeHere,
    Deselect,
    Delete,
    RippleDelete,
    CloseGaps,
    CloseAllGaps,
    Lift,
    Extract,
    Split,
    TrimStart,
    TrimEnd,
    Freeze,
    SpeedCurve,
    TimeKeys,
    Capture,
    DetachAudio,
    SeparateSounds,
    SeparateSides,
    Group,
    Ungroup,
    MakeCompound,
    TakeApart,
    OpenCompound,
    LeaveTimeline,
    MakeIndependent,
    NewTimeline,
    Rename,
    OnOff,
    Crop,
    Track,
    TrackSurface,
    TrackBlur,
    CutOut,
    BehindPeople,
    SwapPlaces,
    AddText,
    AddAdjustment,
    AddCamera,
    Stand3D,
    Play,
    PlayBack,
    Stop,
    PlayForward,
    StepBack,
    StepForward,
    JumpBack,
    JumpForward,
    Start,
    End,
    PrevCut,
    NextCut,
    Marker,
    ClipMarker,
    PrevMarker,
    NextMarker,
    RangeIn,
    RangeOut,
    RangeClear,
    Loop,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    Snap,
    Magnetic,
    Link,
    Ripple,
    Blade,
    Select,
    Fullscreen,
    MatchFrame,
    MatchBack,
    SourceInsert,
    SourceOverwrite,
    SourceEnd,
    Record,
    RecordScreen,
    SyncSound,
    FindBeats,
    TapBeat,
    FindAlike,
    CutMarkers,
    PlaceMarkers,
    BeatsHalf,
    BeatsDouble,
    BeatsShift,
    BeatsClear,
    CutBeats,
    CutBeats2,
    CutBeats4,
    PlaceBeats,
    PlaceBeats2,
    PlaceBeats4,
    FitMusic,
    ShowTones,
    ShowLoudness,
    ShowScopes,
    ShowHistory,
    ScrubSound,
    CopyCredits,
    FillRoom,
    ShowPrompter,
    ShowCaptions,
    Listen,
    PrompterRun,
    PrompterBack,
    PrompterNext,
}

impl Action {
    pub const ALL: &'static [Action] = {
        use Action::*;
        &[
            New,
            Templates,
            Open,
            Projects,
            Save,
            SaveAs,
            SaveTemplate,
            Import,
            ImportCaptions,
            Export,
            Settings,
            Search,
            Tutorial,
            Undo,
            Redo,
            Cut,
            Copy,
            Paste,
            PasteSettings,
            Duplicate,
            SelectAll,
            SelectAfter,
            SelectBefore,
            SelectAfterHere,
            SelectBeforeHere,
            Deselect,
            Delete,
            RippleDelete,
            CloseGaps,
            CloseAllGaps,
            Lift,
            Extract,
            Split,
            TrimStart,
            TrimEnd,
            Freeze,
            SpeedCurve,
            TimeKeys,
            Capture,
            DetachAudio,
            SeparateSounds,
            SeparateSides,
            Group,
            Ungroup,
            MakeCompound,
            TakeApart,
            OpenCompound,
            LeaveTimeline,
            MakeIndependent,
            NewTimeline,
            Rename,
            OnOff,
            Crop,
            Track,
            TrackSurface,
            TrackBlur,
            CutOut,
            BehindPeople,
            SwapPlaces,
            AddText,
            AddAdjustment,
            AddCamera,
            Stand3D,
            Play,
            PlayBack,
            Stop,
            PlayForward,
            StepBack,
            StepForward,
            JumpBack,
            JumpForward,
            Start,
            End,
            PrevCut,
            NextCut,
            Marker,
            ClipMarker,
            PrevMarker,
            NextMarker,
            RangeIn,
            RangeOut,
            RangeClear,
            Loop,
            ZoomIn,
            ZoomOut,
            ZoomFit,
            Snap,
            Magnetic,
            Link,
            Ripple,
            Blade,
            Select,
            Fullscreen,
            MatchFrame,
            MatchBack,
            SourceInsert,
            SourceOverwrite,
            SourceEnd,
            Record,
            RecordScreen,
            SyncSound,
            FindBeats,
            TapBeat,
            FindAlike,
            CutMarkers,
            PlaceMarkers,
            BeatsHalf,
            BeatsDouble,
            BeatsShift,
            BeatsClear,
            CutBeats,
            CutBeats2,
            CutBeats4,
            PlaceBeats,
            PlaceBeats2,
            PlaceBeats4,
            FitMusic,
            ShowTones,
            ShowLoudness,
            ShowScopes,
            ShowHistory,
            ScrubSound,
            CopyCredits,
            FillRoom,
            ShowPrompter,
            ShowCaptions,
            Listen,
            PrompterRun,
            PrompterBack,
            PrompterNext,
        ]
    };

    /// its name in the language of the window, `info` has the English one
    pub fn name(self) -> &'static str {
        t!(self.info().0)
    }
    /// name and default keys
    pub fn info(self) -> (&'static str, &'static str) {
        match self {
            Action::New => ("New project", "Ctrl+N"),
            Action::Templates => ("New from a template", ""),
            Action::SaveTemplate => ("Save as a template", ""),
            Action::Open => ("Open project", "Ctrl+O"),
            Action::Projects => ("All projects", "Ctrl+Shift+O"),
            Action::Save => ("Save", "Ctrl+S"),
            Action::SaveAs => ("Save as", "Ctrl+Alt+S"),
            Action::Import => ("Import media", "Ctrl+I"),
            Action::ImportCaptions => ("Import captions", ""),
            Action::Export => ("Export", "Ctrl+E"),
            Action::Settings => ("Settings", "Ctrl+Comma"),
            Action::Search => ("Search everything", "Ctrl+P"),
            Action::Tutorial => ("Tutorial", ""),
            Action::Undo => ("Undo", "Ctrl+Z"),
            Action::Redo => ("Redo", "Ctrl+Shift+Z"),
            Action::Cut => ("Cut", "Ctrl+X"),
            Action::Copy => ("Copy", "Ctrl+C"),
            Action::Paste => ("Paste", "Ctrl+V"),
            Action::PasteSettings => ("Paste only settings", "Ctrl+Alt+V"),
            Action::Duplicate => ("Duplicate", "Ctrl+D"),
            Action::SelectAll => ("Select all", "Ctrl+A"),
            Action::SelectAfter => ("Select everything after the playhead", "Y"),
            Action::SelectBefore => ("Select everything before the playhead", "Shift+Y"),
            Action::SelectAfterHere => ("Select after the playhead on this track", "Alt+Y"),
            Action::SelectBeforeHere => ("Select before the playhead on this track", "Shift+Alt+Y"),
            Action::Deselect => ("Select nothing", "Escape"),
            Action::Delete => ("Delete", "Delete"),
            Action::RippleDelete => ("Delete and close the gap", "Ctrl+Shift+D"),
            Action::CloseGaps => ("Close the gaps on this track", "Alt+G"),
            Action::CloseAllGaps => ("Close the gaps in all tracks", "Shift+G"),
            Action::Lift => ("Take out the range, leave a gap", "Semicolon"),
            Action::Extract => ("Take out the range and close the gap", "Quote"),
            Action::Split => ("Split at playhead", "Ctrl+B"),
            Action::TrimStart => ("Trim start to playhead", "Q"),
            Action::TrimEnd => ("Trim end to playhead", "W"),
            Action::Freeze => ("Freeze frame", "Shift+F"),
            Action::SpeedCurve => ("Speed curve on the clip", "Ctrl+Shift+V"),
            Action::TimeKeys => ("Keyframes for the time", "Ctrl+Alt+T"),
            Action::Capture => ("Record a movement by hand", ""),
            Action::DetachAudio => ("Detach sound", "Ctrl+Shift+S"),
            Action::SeparateSounds => ("Separate sound tracks", "Ctrl+Shift+T"),
            Action::SeparateSides => ("Separate left and right", "Ctrl+Shift+L"),
            Action::Group => ("Group", "Ctrl+G"),
            Action::Ungroup => ("Ungroup", "Ctrl+Shift+G"),
            Action::MakeCompound => ("Make a compound clip", "Ctrl+Alt+G"),
            Action::TakeApart => ("Take the compound clip apart", "Ctrl+Shift+Alt+G"),
            Action::OpenCompound => ("Open the compound clip", "Ctrl+Down"),
            Action::LeaveTimeline => ("Back to the timeline around this one", "Ctrl+Up"),
            Action::MakeIndependent => ("Give the compound clip a timeline of its own", ""),
            Action::NewTimeline => ("New timeline", ""),
            Action::Rename => ("Rename the clip", "F2"),
            Action::OnOff => ("Switch the clip off or on", "V"),
            Action::Crop => ("Crop in the player", ""),
            Action::Track => ("Follow something in the video", ""),
            Action::TrackSurface => ("Follow a surface with four corners", ""),
            Action::TrackBlur => ("Hide a face or a number plate", ""),
            Action::CutOut => ("Remove the background", ""),
            Action::BehindPeople => ("Put behind the people in the video", ""),
            Action::SwapPlaces => ("Swap the places of two clips", ""),
            Action::AddText => ("Add text", "Ctrl+T"),
            Action::AddAdjustment => ("Add adjustment layer", "Ctrl+Alt+A"),
            Action::AddCamera => ("Add camera", "Ctrl+Alt+C"),
            Action::Stand3D => ("3D on or off", "Ctrl+Alt+3"),
            Action::Play => ("Play or pause", "Space"),
            Action::PlayBack => ("Play backwards, faster each press", "J"),
            Action::Stop => ("Stop", "K"),
            Action::PlayForward => ("Play forwards, faster each press", "L"),
            Action::StepBack => ("One frame back", "Left"),
            Action::StepForward => ("One frame forward", "Right"),
            Action::JumpBack => ("One second back", "Shift+Left"),
            Action::JumpForward => ("One second forward", "Shift+Right"),
            Action::Start => ("Go to start", "Home"),
            Action::End => ("Go to end", "End"),
            Action::PrevCut => ("Previous cut", "Up"),
            Action::NextCut => ("Next cut", "Down"),
            Action::Marker => ("Add marker", "M"),
            Action::ClipMarker => ("Add marker to the clip", "Shift+M"),
            Action::PrevMarker => ("Previous marker", "Shift+Up"),
            Action::NextMarker => ("Next marker", "Shift+Down"),
            Action::RangeIn => ("Range starts here", "I"),
            Action::RangeOut => ("Range ends here", "O"),
            Action::RangeClear => ("Clear range", "Shift+X"),
            Action::Loop => ("Loop playback", "Ctrl+L"),
            Action::ZoomIn => ("Zoom in", "Ctrl+Equals"),
            Action::ZoomOut => ("Zoom out", "Ctrl+Minus"),
            Action::ZoomFit => ("Fit the timeline", "Shift+Z"),
            Action::Snap => ("Snapping", "N"),
            Action::Magnetic => ("Magnetic main track", "P"),
            Action::Link => ("Clips follow the main track", "Backtick"),
            Action::Ripple => ("Ripple trims", "R"),
            Action::Blade => ("Blade: click to cut", "B"),
            Action::Select => ("Select", "A"),
            Action::Fullscreen => ("Fullscreen preview", "Ctrl+F"),
            Action::MatchFrame => ("Show this frame in Source", "F"),
            Action::MatchBack => ("Find the source frame on the timeline", "Alt+F"),
            Action::SourceInsert => ("Insert the source, later clips make room", "Comma"),
            Action::SourceOverwrite => ("Overwrite with the source", "Period"),
            Action::SourceEnd => ("Add the source at the end", "E"),
            Action::Record => ("Record your voice", "Ctrl+Shift+R"),
            Action::RecordScreen => ("Record the screen", "Ctrl+F9"),
            Action::SyncSound => ("Line up by sound", ""),
            Action::FindBeats => ("Find the beats of the music", "Shift+B"),
            Action::TapBeat => ("Tap the beat while it plays", "T"),
            Action::FindAlike => ("Find sounds like this", "Shift+T"),
            Action::CutMarkers => ("Cut at every marker", ""),
            Action::PlaceMarkers => ("One clip per marker", ""),
            Action::BeatsHalf => ("Half as many beats", ""),
            Action::BeatsDouble => ("Twice as many beats", ""),
            Action::BeatsShift => ("Beats half a beat later", ""),
            Action::BeatsClear => ("Remove the beats", ""),
            Action::CutBeats => ("Cut at every beat", ""),
            Action::CutBeats2 => ("Cut at every 2nd beat", ""),
            Action::CutBeats4 => ("Cut at every 4th beat", ""),
            Action::PlaceBeats => ("One clip per beat", ""),
            Action::PlaceBeats2 => ("One clip every 2 beats", ""),
            Action::PlaceBeats4 => ("One clip every 4 beats", ""),
            Action::FitMusic => ("Fit the music to a length", ""),
            Action::ShowTones => ("Tones: look at the sound and repair it", ""),
            Action::ShowLoudness => ("Loudness over time", ""),
            Action::ShowScopes => ("Scopes: measure the colours", ""),
            Action::ShowHistory => ("History of all steps", "Ctrl+Alt+Z"),
            Action::ScrubSound => ("Hear the sound while moving the playhead", "Shift+S"),
            Action::CopyCredits => ("Copy the credits of the sounds", ""),
            Action::FillRoom => ("Fill with the quiet of the room", "Alt+R"),
            Action::ShowPrompter => ("Teleprompter", ""),
            Action::ShowCaptions => ("Captions", "Alt+C"),
            Action::Listen => ("Captions from speech", ""),
            Action::PrompterRun => ("Teleprompter: run or stop", "Alt+P"),
            Action::PrompterBack => ("Teleprompter: a sentence back", "Alt+Up"),
            Action::PrompterNext => ("Teleprompter: the next sentence", "Alt+Down"),
        }
    }

    /// what people from other editors call it, for the search
    pub fn words(self) -> &'static str {
        match self {
            Action::Import => "add load bring files media footage",
            Action::ImportCaptions | Action::ShowCaptions => "subtitles srt vtt",
            Action::Listen => "auto automatic captions subtitles transcribe transcript recognition recognise whisper voice text",
            Action::Export => "render deliver save video share publish",
            Action::Settings => "preferences options",
            Action::Tutorial => "help learn how to start guide tour introduction lesson example",
            Action::PasteSettings => "attributes effects copy grade",
            Action::Duplicate => "clone",
            Action::RippleDelete => "extract ripple",
            Action::Lift | Action::Extract => "in out cut",
            Action::Split => "cut slice scissors add edit",
            Action::Blade => "razor knife scissors tool",
            Action::Select => "selection pointer tool",
            Action::TrimStart => "ripple top head previous edit",
            Action::TrimEnd => "ripple tail next edit",
            Action::Freeze => "hold still stop",
            Action::SpeedCurve => "time remapping ramp velocity slow motion",
            Action::TimeKeys => "time remapping keyframe",
            Action::Capture => "motion sketch gesture path keyframes",
            Action::DetachAudio => "unlink separate extract audio",
            Action::SeparateSounds => "audio channels unlink",
            Action::Group => "link",
            Action::Ungroup => "unlink",
            Action::MakeCompound => "nest nested sequence precompose merge",
            Action::TakeApart => "unnest decompose break",
            Action::NewTimeline => "sequence composition",
            Action::OnOff => "enable disable hide",
            Action::Crop => "cut edges trim",
            Action::Track => "tracking motion track tracker face person car attach",
            Action::TrackBlur => "censor pixelate privacy tracking moving",
            Action::CutOut => "auto cutout cut out person matte without green screen",
            Action::BehindPeople => "title text between person and background depth in front",
            Action::TrackSurface => "tracking planar corner pin screen replace phone sign wall",
            Action::AddText => "title type caption",
            Action::AddAdjustment => "effect on all everything below timeline clip of its own track",
            Action::Stand3D => "layer space",
            Action::Marker | Action::ClipMarker => "bookmark flag",
            Action::RangeIn => "mark in point",
            Action::RangeOut => "mark out point",
            Action::Loop => "repeat",
            Action::ZoomFit => "zoom sequence all",
            Action::Snap => "magnet",
            Action::Magnetic => "gaps ripple",
            Action::Link => "linked selection attached",
            Action::Ripple => "tool edit",
            Action::Fullscreen => "cinema maximise",
            Action::MatchBack => "reverse match frame",
            Action::MatchFrame => "match frame",
            Action::SourceInsert | Action::SourceOverwrite => "three point edit",
            Action::Record => "voiceover voice over microphone narration",
            Action::RecordScreen => "capture screencast screen recorder desktop obs game",
            Action::SyncSound => "synchronise synchronize audio multicam",
            Action::FindBeats => "bpm tempo detect",
            Action::FitMusic => "remix retime song",
            Action::ShowScopes => "waveform vectorscope parade histogram lumetri",
            Action::ShowTones => "spectrogram spectral",
            Action::ShowLoudness => "lufs meter",
            Action::ShowHistory => "undo list",
            Action::Templates | Action::SaveTemplate => "capcut preset slots placeholder reuse",
            Action::FillRoom => "room tone",
            Action::CopyCredits => "freesound attribution licence author description",
            Action::ShowPrompter => "script",
            _ => "",
        }
    }
}

impl Editor {
    pub fn act(&mut self, a: Action) {
        if self.source_focus && self.source_act(a) || self.keys_act(a) || self.mask_act(a) {
            return;
        }
        let head = self.head();
        let second = self.p.fps.f64().round() as i64;
        match a {
            Action::New => self.new_project(),
            Action::Templates => self.show_templates(),
            Action::SaveTemplate => self.save_template(),
            Action::Open => self.ask(Ask::Open),
            Action::Projects => self.all_projects(),
            Action::Save => self.save(),
            Action::SaveAs => self.ask(Ask::SaveAs),
            Action::Import => self.ask(Ask::Import),
            Action::ImportCaptions => self.ask(Ask::Captions),
            Action::Export => self.show_export = true,
            Action::Settings => self.show_settings = true,
            Action::Search => self.search = Some(Default::default()),
            Action::Tutorial => self.leave_for(files::Then::Tutorial),
            Action::Undo if self.alike_back() => {}
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::Cut => {
                self.copy();
                let sel = self.selected();
                self.edit().delete(&sel, false);
            }
            Action::Copy => self.copy(),
            Action::Paste => self.paste(head),
            Action::PasteSettings => crate::ui::inspector::attributes::ask(self),
            // `copy` would leave the clipboard as it is, and something else be pasted
            Action::Duplicate if self.selected().is_empty() => {}
            Action::Duplicate => {
                self.copy();
                let end = self.selected().iter().filter_map(|id| self.p.clip(*id)).map(|c| c.end()).max();
                self.paste(end.unwrap_or(head));
            }
            Action::SelectAll => self.sel = self.p.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips).map(|c| c.id).collect(),
            Action::SelectAfter | Action::SelectBefore | Action::SelectAfterHere | Action::SelectBeforeHere => {
                let after = matches!(a, Action::SelectAfter | Action::SelectAfterHere);
                let here = matches!(a, Action::SelectAfterHere | Action::SelectBeforeHere).then(|| self.p.tracks_of(&self.sel));
                self.sel = self.p.beside(head, after, here.as_ref());
            }
            // the same key closes menus, that is enough for one press
            Action::Deselect if eframe::egui::Popup::is_any_open(&self.ctx) => {}
            Action::Deselect if self.alike_close() => {}
            Action::Deselect if self.files.start.open => self.leave_start(),
            Action::Deselect if self.cropping => self.cropping = false,
            Action::Deselect => {
                self.sel.clear();
                self.fullscreen = false;
                self.blade = false;
            }
            Action::Delete | Action::RippleDelete => {
                let sel = self.selected();
                self.edit().delete(&sel, a == Action::RippleDelete);
                self.sel.clear();
            }
            Action::CloseGaps => {
                let on = self.p.tracks_of(&self.sel);
                let p = self.edit();
                if on.into_iter().map(|t| p.close_gaps(t)).sum::<usize>() == 0 {
                    self.say("There are no gaps on this track");
                }
            }
            Action::CloseAllGaps => {
                if self.edit().close_all_gaps() == 0 {
                    self.say("There is no moment without a clip. Right click a gap to close it on its track");
                }
            }
            Action::Lift | Action::Extract => {
                let Some(range) = self.p.range else {
                    let key = |a| keys::pretty(keys::bound(&self.settings.keys, a));
                    let (from, to) = (key(Action::RangeIn), key(Action::RangeOut));
                    return self.say(tf!("Mark a range first: {from} where it starts, {to} where it ends"));
                };
                let p = self.edit();
                let closed = p.take_out(range, a == Action::Extract);
                p.range = None;
                if closed && a == Action::Lift {
                    self.say("The magnet closed the gap. Switch it off to keep one");
                }
                self.seek(range.0);
            }
            Action::Split => {
                for id in self.under_head(head) {
                    self.edit().split(id, head);
                }
            }
            Action::TrimStart | Action::TrimEnd => {
                for id in self.under_head(head) {
                    let ripple = self.ripple;
                    if a == Action::TrimStart { self.edit().trim_start(id, head, ripple) } else { self.edit().trim_end(id, head, ripple) }
                }
            }
            Action::Freeze => {
                for id in self.under_head(head) {
                    if let Some(new) = self.edit().freeze(id, head, second * 2) {
                        self.sel = [new].into();
                    }
                }
            }
            Action::SpeedCurve | Action::TimeKeys => {
                let ids: Vec<Id> = if self.sel.is_empty() { self.under_head(head) } else { self.selected().into_iter().collect() };
                let p = self.edit();
                for id in ids.iter() {
                    if a == Action::SpeedCurve { p.start_ramp(*id) } else { p.remap(*id) }
                }
                self.show_keys |= a == Action::TimeKeys;
                self.sel.extend(ids);
            }
            Action::Capture => self.capture = !self.capture,
            Action::DetachAudio | Action::SeparateSounds | Action::SeparateSides => {
                let ids: Vec<Id> = if self.sel.is_empty() { self.under_head(head) } else { self.selected().into_iter().collect() };
                for id in ids {
                    let p = self.edit();
                    // the picture and its detached sound are both selected, only one of them is heard
                    if p.clip(id).is_none_or(|c| c.muted) {
                        continue;
                    }
                    match a {
                        Action::DetachAudio => p.detach_audio(id),
                        Action::SeparateSounds => p.separate_sounds(id),
                        _ => p.separate_sides(id),
                    }
                }
            }
            Action::Group | Action::Ungroup => {
                let sel = self.selected();
                let p = self.edit();
                let g = (a == Action::Group).then(|| p.id());
                for id in sel {
                    if let Some(c) = p.clip_mut(id) {
                        c.group = g;
                    }
                }
            }
            Action::MakeCompound
            | Action::TakeApart
            | Action::OpenCompound
            | Action::LeaveTimeline
            | Action::MakeIndependent
            | Action::NewTimeline => self.line_act(a),
            Action::Rename => {
                if self.sel.is_empty() {
                    self.sel = self.under_head(head).into_iter().take(1).collect();
                }
                self.show_panel = Some(Panel::Details);
                self.focus_name = !self.sel.is_empty();
            }
            Action::Crop if self.cropping => self.cropping = false,
            Action::Crop => {
                let Some(&id) = self.sel.first().or(self.under_head(head).first()) else {
                    return self.say("Select the clip to crop, or move the playhead over it");
                };
                let Some(c) = self.p.clip(id) else { return };
                self.open_tab = Some(if matches!(c.kind, Kind::Media(_)) { "Video" } else { "Position" });
                // the edges are in the player only while the clip is
                if !(c.start..c.end()).contains(&head) {
                    self.seek(c.start);
                }
                (self.sel, self.start_crop, self.show_panel) = ([id].into(), true, Some(Panel::Details));
            }
            Action::Track => self.track_something(false, Then::Nothing),
            Action::TrackSurface => self.track_something(true, Then::Nothing),
            Action::TrackBlur => self.track_something(false, Then::Hide),
            Action::CutOut => {
                let sel = if self.sel.is_empty() { self.under_head(head).into_iter().collect() } else { self.selected() };
                let ids: BTreeSet<Id> =
                    sel.into_iter().filter(|id| self.p.clip(*id).is_some_and(|c| self.p.film_of(c).is_some())).collect();
                if ids.is_empty() {
                    return self.say(
                        "Select a video or a photo first, or move the playhead over one. In a compound clip it goes on the videos inside",
                    );
                }
                let kind = EffectKind::find("people").unwrap();
                let has = |c: &Clip| c.effects.iter().any(|e| e.kind == kind.key);
                for id in &ids {
                    // twice would be of no use, but the panel shows how far it is
                    if !self.p.clip(*id).is_some_and(has)
                        && let Some(c) = self.edit().clip_mut(*id)
                    {
                        c.add_effect(kind);
                    }
                }
                self.go_see(&ids);
                (self.sel, self.open_tab, self.show_panel) = (ids, Some(crate::ui::inspector::effects::TAB), Some(Panel::Details));
            }
            Action::BehindPeople => {
                let ids = self.selected();
                let p = self.edit();
                let new: BTreeSet<Id> = ids.iter().flat_map(|id| p.put_behind_people(*id)).collect();
                if new.is_empty() {
                    return self.say("Select a title or a picture that lies above a video");
                }
                self.go_see(&ids);
                (self.sel, self.open_tab, self.show_panel) = (new, Some(crate::ui::inspector::effects::TAB), Some(Panel::Details));
            }
            Action::SwapPlaces => self.swap_places(),
            Action::OnOff => {
                let ids: BTreeSet<Id> = if self.sel.is_empty() { self.under_head(head).into_iter().collect() } else { self.selected() };
                let p = self.edit();
                let all = p.tracks.iter_mut().filter(|t| !t.lock).flat_map(|t| &mut t.clips);
                let mut clips: Vec<&mut Clip> = all.filter(|c| ids.contains(&c.id)).collect();
                // when some are off and some are on, all go off first
                let off = clips.iter().any(|c| !c.off);
                clips.iter_mut().for_each(|c| c.off = off);
            }
            Action::AddText => {
                let p = self.edit();
                let id = p.id();
                p.place_above(Clip::new(
                    id,
                    Kind::Text(TextStyle { text: crate::lang::sample("Text"), ..Default::default() }),
                    head,
                    second * 3,
                ));
                (self.sel, self.focus_text) = ([id].into(), true);
            }
            Action::AddAdjustment => {
                // over what is selected, or from here on
                let sel = self.selected();
                let clips = || sel.iter().filter_map(|id| self.p.clip(*id));
                let span = clips().map(|c| c.start).min().zip(clips().map(|c| c.end()).max());
                self.add_layer(&[], span);
            }
            Action::AddCamera => {
                let what = SPACE_PRESETS.iter().find(|p| p.name == "Camera").expect("it is in the table");
                crate::ui::library::space::put(self, what);
            }
            Action::Stand3D => {
                let sel = crate::ui::inspector::Sel::new(&self.p, &self.selected(), |t, c, _| t.kind == TrackKind::Video && c.can_stand());
                if !sel.ids.is_empty() {
                    let on = sel.clips().any(|c| c.space.is_none());
                    crate::ui::inspector::space::stand(self, &sel, on);
                }
            }
            Action::Play => self.play(if self.rate == 0.0 { 1.0 } else { 0.0 }),
            Action::Stop => self.play(0.0),
            Action::PlayForward => self.play(if self.rate >= 1.0 { (self.rate * 2.0).min(8.0) } else { 1.0 }),
            Action::PlayBack => self.play(if self.rate <= -1.0 { (self.rate * 2.0).max(-8.0) } else { -1.0 }),
            Action::StepBack => self.scrub(head - 1),
            Action::StepForward => self.scrub(head + 1),
            Action::JumpBack => self.scrub(head - second),
            Action::JumpForward => self.scrub(head + second),
            Action::Start => self.seek(0),
            Action::End => self.seek(self.p.duration()),
            Action::PrevCut | Action::NextCut => {
                let clips = self.p.tracks.iter().flat_map(|t| &t.clips).flat_map(|c| [c.start, c.end()]);
                let cuts: BTreeSet<i64> = clips.chain(self.p.marks().into_iter().filter(|m| !m.2.found).map(|m| m.0)).chain([0]).collect();
                let to = if a == Action::PrevCut { cuts.range(..head).next_back() } else { cuts.range(head + 1..).next() };
                if let Some(&t) = to {
                    self.seek(t);
                }
            }
            Action::Marker => {
                let p = self.edit();
                if let Some(i) = p.markers.iter().position(|m| m.t == head) {
                    p.markers.remove(i);
                } else {
                    p.markers.push(Marker { t: head, color: theme::MARKERS[0], ..Default::default() });
                    p.markers.sort_by_key(|m| m.t);
                }
            }
            Action::ClipMarker => {
                // of a picture with its separated sound one is enough
                let ids = self.under_head(head);
                let Some(c) = ids.first().and_then(|id| self.edit().clip_mut(*id)) else { return };
                let t = head - c.start;
                match c.marks.iter().position(|m| m.t == t) {
                    Some(i) => _ = c.marks.remove(i),
                    None => c.marks.push(Marker { t, color: theme::MARKERS[3], ..Default::default() }),
                }
            }
            Action::PrevMarker | Action::NextMarker => {
                let marks = self.p.marks();
                let mut all = marks.iter().map(|m| m.0);
                let to = if a == Action::PrevMarker { all.rfind(|t| *t < head) } else { all.find(|t| *t > head) };
                if let Some(t) = to {
                    self.seek(t);
                }
            }
            Action::RangeIn => {
                let end = self.p.range.map_or(self.p.duration(), |r| r.1);
                self.edit().range = Some((head, end.max(head + 1)));
            }
            Action::RangeOut => {
                let start = self.p.range.map_or(0, |r| r.0);
                self.edit().range = Some((start.min(head), head + 1));
            }
            Action::RangeClear => self.edit().range = None,
            Action::Loop => self.looping = !self.looping,
            Action::ZoomIn => self.zoom(1.4),
            Action::ZoomOut => self.zoom(1.0 / 1.4),
            Action::ZoomFit => self.zoom_fit = true,
            Action::Snap => self.snap = !self.snap,
            Action::CopyCredits => self.copy_credits(),
            Action::FillRoom => match self.holes() {
                Ok(h) => self.fill_room(h),
                Err(e) => self.say(e),
            },
            Action::ScrubSound => {
                self.settings.scrub_sound = !self.settings.scrub_sound;
                if let Err(e) = self.settings.save() {
                    self.complain(e);
                }
            }
            Action::Magnetic => {
                let p = self.edit();
                p.magnetic = !p.magnetic;
            }
            Action::Link => {
                let p = self.edit();
                p.linked = !p.linked;
            }
            Action::Ripple => self.ripple = !self.ripple,
            Action::Blade => self.blade = true,
            Action::Select => self.blade = false,
            Action::Fullscreen => self.fullscreen = !self.fullscreen,
            Action::MatchFrame => self.match_frame(),
            Action::MatchBack => self.match_back(),
            Action::SourceInsert => self.source_put(Put::Insert),
            Action::SourceOverwrite => self.source_put(Put::Overwrite),
            Action::SourceEnd => self.source_put(Put::End),
            Action::Record => {
                self.show_panel = Some(Panel::Record);
                self.record_act();
            }
            Action::RecordScreen => {
                let open = self.record.shown();
                self.show_panel = Some(Panel::Record);
                self.film_act(open);
            }
            Action::ShowTones => self.show_panel = Some(Panel::Tones),
            Action::ShowLoudness => self.show_panel = Some(Panel::Loudness),
            Action::ShowScopes => self.show_panel = Some(Panel::Scopes),
            Action::ShowCaptions => self.show_captions(),
            Action::Listen => crate::ui::speech::open(self, false),
            Action::ShowPrompter => self.show_panel = Some(Panel::Prompter),
            Action::PrompterRun | Action::PrompterBack | Action::PrompterNext => self.prompter_act(a),
            Action::ShowHistory => self.show_panel = Some(Panel::History),
            Action::SyncSound
            | Action::FindBeats
            | Action::TapBeat
            | Action::FindAlike
            | Action::CutMarkers
            | Action::PlaceMarkers
            | Action::BeatsHalf
            | Action::BeatsDouble
            | Action::BeatsShift
            | Action::BeatsClear
            | Action::CutBeats
            | Action::CutBeats2
            | Action::CutBeats4
            | Action::PlaceBeats
            | Action::PlaceBeats2
            | Action::PlaceBeats4
            | Action::FitMusic => self.music_act(a),
        }
    }

    /// Would this do anything now? For menus, a line that does nothing is grey. The key always works, some of them say what is missing.
    pub fn can(&self, a: Action) -> bool {
        let sel = || self.selected();
        let line = |id: &Id| self.p.clip(*id).and_then(|c| self.p.media_of(c)).filter(|m| m.is_line()).map(|m| m.id);
        match a {
            Action::Cut
            | Action::Copy
            | Action::Duplicate
            | Action::Delete
            | Action::RippleDelete
            | Action::Stand3D
            | Action::BehindPeople
            | Action::MakeCompound => !self.sel.is_empty(),
            Action::Paste => self.clipboard.is_some() || !self.keys.clipboard.is_empty(),
            Action::PasteSettings => self.clipboard.is_some() && !self.sel.is_empty(),
            Action::Lift | Action::Extract => self.p.range.is_some(),
            Action::Group => sel().len() > 1,
            Action::Ungroup => sel().iter().any(|id| self.p.clip(*id).is_some_and(|c| c.group.is_some())),
            Action::OpenCompound | Action::TakeApart => sel().iter().any(|id| line(id).is_some()),
            Action::LeaveTimeline => self.way().len() > 1,
            Action::MakeIndependent => sel().iter().filter_map(line).any(|m| self.p.uses(m) > 1),
            Action::Split
            | Action::Freeze
            | Action::OnOff
            | Action::Crop
            | Action::Track
            | Action::TrackSurface
            | Action::TrackBlur
            | Action::CutOut
            | Action::Rename
            | Action::DetachAudio
            | Action::CloseGaps
            | Action::CloseAllGaps => self.p.tracks.iter().any(|t| !t.clips.is_empty()),
            _ => true,
        }
    }

    /// The selected clips under the playhead. With none selected the main clip there and what is grouped
    /// to it, so music and titles are left alone, and only without one of those everything.
    pub(in crate::ui) fn under_head(&self, head: i64) -> Vec<Id> {
        let here = |c: &&Clip| c.start <= head && head < c.end();
        let all: BTreeSet<Id> = self.p.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips).filter(here).map(|c| c.id).collect();
        let main = self.p.of_kind(TrackKind::Video).first().and_then(|&t| Some(self.p.tracks[t].clips[self.p.tracks[t].at(head)?].id));
        let main = self.p.with_groups(&main.into_iter().collect());
        for some in [self.selected(), main] {
            if !some.is_disjoint(&all) {
                return all.intersection(&some).copied().collect();
            }
        }
        all.into_iter().collect()
    }

    pub(in crate::ui) fn copy(&mut self) {
        let sel = self.selected();
        if sel.is_empty() {
            return;
        }
        self.keys.clipboard.clear();
        self.clipboard = Some((self.p.clone(), sel));
        // egui only reports a paste when the system clipboard holds something
        self.ctx.copy_text("rustcut clips".into());
    }

    /// Put the copied clips at `at`, on their old tracks when there is room. They can come from another project.
    fn paste(&mut self, at: i64) {
        let Some((from, ids)) = self.clipboard.clone() else { return };
        let mut from = (*from).clone();
        if from.fps != self.p.fps {
            from.set_fps(self.p.fps);
        }
        let clips = || from.tracks.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().map(move |c| (t, tr.kind, c)));
        let mut clips: Vec<_> = clips().filter(|c| ids.contains(&c.2.id)).collect();
        // backgrounds last: a new track for them moves all others up by one
        clips.sort_by_key(|c| from.tracks[c.0].under);
        let Some(first) = clips.iter().map(|c| c.2.start).min() else { return };
        let mut new = BTreeSet::new();
        let mut groups = std::collections::BTreeMap::new();
        let (mut copies, mut known) = (vec![], Default::default());
        for (t, kind, old) in clips {
            let p = self.edit();
            let Some(mut c) = p.bring(&from, old, &mut known) else { continue };
            if let Some(why) = p.media_of(&c).map(|m| m.id).and_then(|m| p.refuses(m)) {
                self.say(tf!("Not pasted: {}", why.to_lowercase()));
                continue;
            }
            let p = self.edit();
            c.id = p.id();
            copies.push((old.id, c.id));
            c.start += at - first;
            c.group = c.group.map(|g| *groups.entry(g).or_insert_with(|| p.id()));
            new.insert(c.id);
            if p.tracks
                .get(t)
                .is_some_and(|o| o.kind == kind && !o.lock && o.captions <= from.tracks[t].captions && o.free(c.start, c.end()))
            {
                p.tracks[t].clips.push(c);
                p.tracks[t].sort();
            } else if from.tracks[t].under {
                p.place_under(c);
            } else {
                p.place(kind, c);
            }
        }
        self.edit().settle_copies(&copies);
        self.sel = new;
    }
}
