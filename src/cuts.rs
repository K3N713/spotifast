//! Cuts: play only the part of a song you like.
//!
//! Each saved clip names a song, a start and an end. Whenever that song
//! plays, from anywhere, playback jumps to the start and moves on at the end.
//! Clips are kept in `cuts.json` beside `settings.json`, in the same format
//! the Cuts web page and the Spicetify extension copy and paste.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Starts this close to the beginning are not worth a jump.
pub const MIN_JUMP_MS: u32 = 1500;
/// How long to give a seek at the start of a song before checking it landed.
const START_SETTLE: Duration = Duration::from_millis(900);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Clip {
    pub uri: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub artist: String,
    /// The song's length in milliseconds, 0 when unknown.
    #[serde(default)]
    pub dur: u32,
    pub start: u32,
    pub end: u32,
    #[serde(default)]
    pub label: String,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AtEnd {
    #[default]
    Next,
    Pause,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    #[serde(default = "yes")]
    on: bool,
    #[serde(default)]
    at_end: AtEnd,
    #[serde(default)]
    clips: Vec<Clip>,
}

fn yes() -> bool {
    true
}

/// What playback should do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Seek(u32),
    Next,
    /// Pause, then wait at this position.
    Pause(u32),
}

/// The clip editor's fields, as typed.
#[derive(Clone, Debug, Default)]
pub struct Form {
    pub uri: String,
    pub name: String,
    pub artist: String,
    pub dur: u32,
    pub start: String,
    pub end: String,
    pub label: String,
}

pub struct Cuts {
    pub clips: BTreeMap<String, Clip>,
    pub on: bool,
    pub at_end: AtEnd,
    /// Changed since the last save.
    pub dirty: bool,
    // Engine state.
    last_uri: String,
    last_pos: u32,
    ended_for: Option<String>,
    start_due: Option<(Instant, u8)>,
    // Window state.
    pub open: bool,
    pub form: Form,
    pub import_text: String,
    pub message: Option<(String, bool)>,
}

impl Default for Cuts {
    fn default() -> Self {
        Self {
            clips: BTreeMap::new(),
            on: true,
            at_end: AtEnd::Next,
            dirty: false,
            last_uri: String::new(),
            last_pos: 0,
            ended_for: None,
            start_due: None,
            open: false,
            form: Form::default(),
            import_text: String::new(),
            message: None,
        }
    }
}

impl Cuts {
    pub fn load(path: &std::path::Path) -> Self {
        let mut cuts = Self::default();
        if let Ok(text) = std::fs::read_to_string(path)
            && let Ok(stored) = serde_json::from_str::<Stored>(&text)
        {
            cuts.on = stored.on;
            cuts.at_end = stored.at_end;
            for clip in stored.clips {
                if valid(&clip) {
                    cuts.clips.insert(clip.uri.clone(), clip);
                }
            }
        }
        cuts
    }

    /// The file's text, for the app's background writer.
    pub fn encode(&self) -> Option<String> {
        serde_json::to_string_pretty(&Stored {
            on: self.on,
            at_end: self.at_end,
            clips: self.clips.values().cloned().collect(),
        })
        .ok()
    }

    /// Every clip, in the order the list shows them.
    pub fn sorted(&self) -> Vec<Clip> {
        let mut all: Vec<Clip> = self.clips.values().cloned().collect();
        all.sort_by_key(|clip| (clip.name.to_lowercase(), clip.start));
        all
    }

    pub fn active_for(&self, uri: &str) -> bool {
        self.on && self.clips.contains_key(uri)
    }

    /// Fills the editor with a song, and its clip if it has one.
    pub fn edit(&mut self, uri: &str, name: &str, artist: &str, dur: u32) {
        let existing = self.clips.get(uri);
        self.form = Form {
            uri: uri.to_string(),
            name: existing.map_or(name, |c| c.name.as_str()).to_string(),
            artist: existing.map_or(artist, |c| c.artist.as_str()).to_string(),
            dur: if dur > 0 {
                dur
            } else {
                existing.map_or(0, |c| c.dur)
            },
            start: existing.map(|c| fmt(c.start)).unwrap_or_default(),
            end: existing.map(|c| fmt(c.end)).unwrap_or_default(),
            label: existing.map(|c| c.label.clone()).unwrap_or_default(),
        };
        self.message = None;
        self.open = true;
    }

    /// Saves the editor's clip, or says what is wrong with it.
    pub fn save_form(&mut self) -> Result<Clip, String> {
        let form = self.form.clone();
        if form.uri.is_empty() {
            return Err("Play a song first, or right-click one and choose Set clip".into());
        }
        let start = if form.start.trim().is_empty() {
            0
        } else {
            parse(&form.start).ok_or("Start should look like 0:45")?
        };
        let mut end = if form.end.trim().is_empty() {
            if form.dur > 0 {
                form.dur
            } else {
                start + 30_000
            }
        } else {
            parse(&form.end).ok_or("End should look like 2:10")?
        };
        if form.dur > 0 {
            end = end.min(form.dur);
            if start >= form.dur {
                return Err(format!("Start is after the song ends ({})", fmt(form.dur)));
            }
        }
        if end < start + 1000 {
            return Err("End needs to be at least a second after the start".into());
        }
        let clip = Clip {
            uri: form.uri.clone(),
            name: if form.name.is_empty() {
                "Song".into()
            } else {
                form.name
            },
            artist: form.artist,
            dur: form.dur,
            start,
            end,
            label: form.label.trim().to_string(),
        };
        self.clips.insert(clip.uri.clone(), clip.clone());
        self.dirty = true;
        // A clip saved for the playing song takes effect from here.
        if self.last_uri == clip.uri {
            self.ended_for = None;
        }
        Ok(clip)
    }

    pub fn remove(&mut self, uri: &str) {
        if self.clips.remove(uri).is_some() {
            self.dirty = true;
        }
    }

    pub fn export(&self) -> String {
        serde_json::to_string(&self.sorted()).unwrap_or_else(|_| "[]".into())
    }

    /// Adds the clips in text copied from Cuts anywhere. Returns how many.
    pub fn import(&mut self, text: &str) -> Option<usize> {
        let value: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
        let list = value.as_array()?;
        let num = |v: &serde_json::Value, key: &str| {
            v.get(key)
                .and_then(serde_json::Value::as_f64)
                .map(|n| n.max(0.0).round() as u32)
        };
        let string = |v: &serde_json::Value, key: &str| {
            v.get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let mut added = 0;
        for item in list {
            let clip = Clip {
                uri: string(item, "uri"),
                name: string(item, "name"),
                artist: string(item, "artist"),
                dur: num(item, "dur").unwrap_or(0),
                start: num(item, "start").unwrap_or(0),
                end: num(item, "end").unwrap_or(0),
                label: string(item, "label"),
            };
            if valid(&clip) {
                self.clips.insert(clip.uri.clone(), clip);
                added += 1;
            }
        }
        if added > 0 {
            self.dirty = true;
        }
        Some(added)
    }

    /// Called every frame with what is playing. Says what to do, if anything.
    pub fn check(&mut self, uri: &str, pos: u32, playing: bool, loading: bool) -> Option<Step> {
        if uri != self.last_uri {
            self.last_uri = uri.to_string();
            self.last_pos = pos;
            self.ended_for = None;
            self.start_due = self
                .clips
                .get(uri)
                .filter(|clip| self.on && clip.start >= MIN_JUMP_MS)
                .map(|_| (Instant::now(), 0));
            return None;
        }
        let Some(clip) = self.clips.get(uri).filter(|_| self.on).cloned() else {
            self.start_due = None;
            self.last_pos = pos;
            return None;
        };

        // Jump to the start once the song is really playing, then check the
        // jump landed: a seek right as a song loads is sometimes dropped.
        if let Some((since, tries)) = self.start_due {
            if loading || !playing {
                self.last_pos = pos;
                return None;
            }
            let missed = pos + MIN_JUMP_MS < clip.start;
            if tries == 0 || (since.elapsed() >= START_SETTLE && missed && tries < 3) {
                self.start_due = Some((Instant::now(), tries + 1));
                self.last_pos = clip.start;
                return Some(Step::Seek(clip.start));
            }
            if since.elapsed() >= START_SETTLE {
                self.start_due = None;
            }
            self.last_pos = pos;
            return None;
        }

        // The song began again (repeat one, or Previous): back to the start.
        if self.last_pos > 3000 && pos < MIN_JUMP_MS {
            self.ended_for = None;
            if clip.start >= MIN_JUMP_MS {
                self.start_due = Some((Instant::now(), 0));
            }
            self.last_pos = pos;
            return None;
        }

        // Reached the end by playing into it, not by dragging past it.
        let crossed = self.last_pos < clip.end
            && pos + 80 >= clip.end
            && pos.saturating_sub(self.last_pos) < 5000;
        if playing && !loading && crossed && self.ended_for.as_deref() != Some(uri) {
            self.ended_for = Some(uri.to_string());
            self.last_pos = pos;
            return Some(match self.at_end {
                AtEnd::Next => Step::Next,
                AtEnd::Pause => Step::Pause(if clip.start >= MIN_JUMP_MS {
                    clip.start
                } else {
                    0
                }),
            });
        }
        self.last_pos = pos;
        None
    }

    /// How soon the window must look again to stop the playing song on time.
    pub fn wake_in(&self, uri: &str, pos: u32, playing: bool) -> Option<Duration> {
        if !playing || !self.on {
            return None;
        }
        if self.start_due.is_some() {
            return Some(Duration::from_millis(100));
        }
        let clip = self.clips.get(uri)?;
        (pos < clip.end).then(|| Duration::from_millis(u64::from(clip.end - pos).min(250)))
    }
}

fn valid(clip: &Clip) -> bool {
    (clip.uri.starts_with("spotify:track:") || clip.uri.starts_with("spotify:episode:"))
        && clip.end >= clip.start + 1000
}

/// "1:23", "83" or "1:23.5" in milliseconds.
pub fn parse(text: &str) -> Option<u32> {
    let text = text.trim().replace(',', ".");
    if text.is_empty() {
        return None;
    }
    let mut seconds = 0.0_f64;
    for part in text.split(':') {
        let value: f64 = part.trim().parse().ok()?;
        if !value.is_finite() || value < 0.0 {
            return None;
        }
        seconds = seconds * 60.0 + value;
    }
    Some((seconds * 1000.0).round() as u32)
}

/// Milliseconds as "1:23" or "1:23.5".
pub fn fmt(ms: u32) -> String {
    let tenths = (ms + 50) / 100;
    let minutes = tenths / 600;
    let rest = tenths % 600;
    let (secs, tenth) = (rest / 10, rest % 10);
    if tenth == 0 {
        format!("{minutes}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}.{tenth}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_clip(start: u32, end: u32) -> Cuts {
        let mut cuts = Cuts::default();
        cuts.clips.insert(
            "spotify:track:a".into(),
            Clip {
                uri: "spotify:track:a".into(),
                name: "A".into(),
                artist: String::new(),
                dur: 200_000,
                start,
                end,
                label: String::new(),
            },
        );
        cuts
    }

    #[test]
    fn times_round_trip() {
        assert_eq!(parse("1:23"), Some(83_000));
        assert_eq!(parse("83"), Some(83_000));
        assert_eq!(parse("1:23.5"), Some(83_500));
        assert_eq!(parse("x"), None);
        assert_eq!(fmt(83_000), "1:23");
        assert_eq!(fmt(83_500), "1:23.5");
        assert_eq!(fmt(5_000), "0:05");
    }

    #[test]
    fn jumps_to_start_then_skips_at_end() {
        let mut cuts = with_clip(45_000, 60_000);
        assert_eq!(cuts.check("spotify:track:a", 0, true, false), None);
        assert_eq!(
            cuts.check("spotify:track:a", 100, true, false),
            Some(Step::Seek(45_000))
        );
        cuts.start_due = None;
        assert_eq!(cuts.check("spotify:track:a", 59_800, true, false), None);
        assert_eq!(
            cuts.check("spotify:track:a", 60_050, true, false),
            Some(Step::Next)
        );
        assert_eq!(cuts.check("spotify:track:a", 60_300, true, false), None);
    }

    #[test]
    fn dragging_past_the_end_does_not_skip() {
        let mut cuts = with_clip(0, 60_000);
        cuts.check("spotify:track:a", 10_000, true, false);
        assert_eq!(cuts.check("spotify:track:a", 90_000, true, false), None);
    }

    #[test]
    fn imports_the_web_page_format() {
        let mut cuts = Cuts::default();
        let text = r#"[{"uri":"spotify:track:abc","name":"S","artist":"X","dur":200000,"start":45000,"end":130000,"label":""}]"#;
        assert_eq!(cuts.import(text), Some(1));
        assert_eq!(cuts.clips["spotify:track:abc"].start, 45_000);
    }
}
