//! Automix: plays a queue of tracks on its own, mixing each one into the next
//! on the other deck.
//!
//! The logic is a pure state machine: every frame the app hands it what the
//! decks are doing ([`DeckView`]) and applies the [`Action`]s it returns.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MixType {
    /// Fade on whole bars over the trimmed ends, tempo matched.
    #[default]
    Smart,
    /// Fade over the ends with leading/trailing silence removed.
    FadeTrim,
    /// Fade over the very end of the file.
    FadeFull,
    /// No fade: start the next track as soon as the current one ends.
    Cut,
}

impl MixType {
    pub const ALL: [MixType; 4] = [
        MixType::Smart,
        MixType::FadeTrim,
        MixType::FadeFull,
        MixType::Cut,
    ];

    pub fn name(self) -> &'static str {
        match self {
            MixType::Smart => "Smart (bars, beat-matched)",
            MixType::FadeTrim => "Fade, silence removed",
            MixType::FadeFull => "Fade, full track",
            MixType::Cut => "Back to back",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutomixSettings {
    pub mix_type: MixType,
    pub fade_secs: f32,
    pub repeat: bool,
    pub shuffle: bool,
    pub remove_played: bool,
    pub beat_match: bool,
}

impl Default for AutomixSettings {
    fn default() -> Self {
        Self {
            mix_type: MixType::Smart,
            fade_secs: 8.0,
            repeat: false,
            shuffle: false,
            remove_played: true,
            beat_match: true,
        }
    }
}

/// What automix needs to know about a deck.
#[derive(Debug, Clone, Default)]
pub struct DeckView {
    pub path: Option<PathBuf>,
    pub loading: bool,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    /// First and last audible moments.
    pub audible: (f64, f64),
    /// Tempo at normal speed.
    pub bpm: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Load {
        deck: usize,
        path: PathBuf,
    },
    Play {
        deck: usize,
    },
    Pause {
        deck: usize,
    },
    Seek {
        deck: usize,
        seconds: f64,
    },
    /// Match `deck`'s tempo (and phase) to the other deck.
    MatchTempo {
        deck: usize,
    },
    Crossfader(f32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Starting {
        deck: usize,
    },
    OnAir {
        deck: usize,
    },
    Mixing {
        from: usize,
        to: usize,
        start: f64,
        length: f64,
    },
}

#[derive(Debug)]
pub struct Automix {
    pub queue: Vec<PathBuf>,
    enabled: bool,
    next: usize,
    phase: Phase,
    /// Track being loaded for automix, and on which deck.
    pending: Option<(usize, PathBuf)>,
    mix_now: bool,
    rng: u32,
}

impl Default for Automix {
    fn default() -> Self {
        Self {
            queue: Vec::new(),
            enabled: false,
            next: 0,
            phase: Phase::Idle,
            pending: None,
            mix_now: false,
            rng: 0x9e37_79b9,
        }
    }
}

fn side(deck: usize) -> f32 {
    if deck == 0 { -1.0 } else { 1.0 }
}

impl Automix {
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn is_mixing(&self) -> bool {
        matches!(self.phase, Phase::Mixing { .. })
    }

    /// Deck currently on air, if automix is driving one.
    pub fn on_air(&self) -> Option<usize> {
        match self.phase {
            Phase::OnAir { deck } | Phase::Starting { deck } => Some(deck),
            Phase::Mixing { to, .. } => Some(to),
            Phase::Idle => None,
        }
    }

    /// Starts automix. If a deck is already playing it stays on air
    /// (`on_air` picks which one when both are).
    pub fn start(&mut self, decks: &[DeckView; 2], on_air: usize) {
        self.enabled = true;
        self.mix_now = false;
        self.pending = None;
        self.phase = match (decks[0].playing, decks[1].playing) {
            (true, true) => Phase::OnAir { deck: on_air },
            (true, false) => Phase::OnAir { deck: 0 },
            (false, true) => Phase::OnAir { deck: 1 },
            (false, false) => Phase::Idle,
        };
    }

    pub fn stop(&mut self) {
        self.enabled = false;
        self.phase = Phase::Idle;
        self.pending = None;
    }

    /// Starts the transition to the next track right away.
    pub fn mix_now(&mut self) {
        self.mix_now = true;
    }

    fn random(&mut self) -> u32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng
    }

    /// Takes the next track out of the queue (or points past it).
    fn take_next(&mut self, settings: &AutomixSettings) -> Option<PathBuf> {
        if self.queue.is_empty() {
            return None;
        }
        let index = if settings.shuffle {
            self.random() as usize % self.queue.len()
        } else {
            if self.next >= self.queue.len() {
                if !settings.repeat || settings.remove_played {
                    return None;
                }
                self.next = 0;
            }
            self.next
        };
        if settings.remove_played {
            Some(self.queue.remove(index))
        } else {
            self.next = index + 1;
            Some(self.queue[index].clone())
        }
    }

    /// Where the outgoing track starts fading out.
    fn mix_point(view: &DeckView, s: &AutomixSettings) -> f64 {
        let end = match s.mix_type {
            MixType::FadeFull => view.duration,
            _ => view.audible.1.min(view.duration),
        };
        let mut fade = f64::from(s.fade_secs.max(0.0));
        match s.mix_type {
            MixType::Cut => fade = 0.0,
            MixType::Smart => {
                if let Some(bpm) = view.bpm {
                    // Whole bars of 4 beats.
                    let bar = 4.0 * 60.0 / bpm;
                    fade = (fade / bar).round().max(1.0) * bar;
                }
            }
            _ => {}
        }
        (end - fade).max(0.0)
    }

    /// Where the incoming track starts.
    fn intro_point(view: &DeckView, s: &AutomixSettings) -> f64 {
        match s.mix_type {
            MixType::FadeFull => 0.0,
            _ => view.audible.0,
        }
    }

    pub fn tick(&mut self, decks: &[DeckView; 2], s: &AutomixSettings) -> Vec<Action> {
        let mut actions = Vec::new();
        if !self.enabled {
            return actions;
        }
        let ready = |pending: &Option<(usize, PathBuf)>, deck: usize| {
            pending.as_ref().is_some_and(|(d, p)| {
                *d == deck && decks[deck].path.as_ref() == Some(p) && !decks[deck].loading
            })
        };
        match self.phase {
            Phase::Idle => match self.take_next(s) {
                Some(path) => {
                    actions.push(Action::Load {
                        deck: 0,
                        path: path.clone(),
                    });
                    self.pending = Some((0, path));
                    self.phase = Phase::Starting { deck: 0 };
                }
                None => self.stop(),
            },
            Phase::Starting { deck } => {
                if ready(&self.pending, deck) {
                    actions.push(Action::Seek {
                        deck,
                        seconds: Self::intro_point(&decks[deck], s),
                    });
                    actions.push(Action::Crossfader(side(deck)));
                    actions.push(Action::Play { deck });
                    self.pending = None;
                    self.phase = Phase::OnAir { deck };
                }
            }
            Phase::OnAir { deck } => {
                let other = 1 - deck;
                if self.pending.is_none() && !decks[other].playing {
                    if let Some(path) = self.take_next(s) {
                        actions.push(Action::Load {
                            deck: other,
                            path: path.clone(),
                        });
                        self.pending = Some((other, path));
                    } else if !decks[deck].playing {
                        // Nothing left to play.
                        self.stop();
                        return actions;
                    }
                }
                let current = &decks[deck];
                let due = self.mix_now
                    || !current.playing
                    || current.position >= Self::mix_point(current, s);
                if due && ready(&self.pending, other) {
                    actions.push(Action::Seek {
                        deck: other,
                        seconds: Self::intro_point(&decks[other], s),
                    });
                    if s.beat_match
                        && s.mix_type != MixType::Cut
                        && let (Some(a), Some(b)) = (current.bpm, decks[other].bpm)
                        && (a / b - 1.0).abs() < 0.08
                    {
                        actions.push(Action::MatchTempo { deck: other });
                    }
                    actions.push(Action::Play { deck: other });
                    let remaining = (current.duration - current.position).max(0.0);
                    let length = if s.mix_type == MixType::Cut || !current.playing {
                        0.0
                    } else {
                        let end = match s.mix_type {
                            MixType::FadeFull => current.duration,
                            _ => current.audible.1,
                        };
                        (end - current.position).clamp(0.5, remaining.max(0.5))
                    };
                    self.phase = Phase::Mixing {
                        from: deck,
                        to: other,
                        start: current.position,
                        length,
                    };
                    self.pending = None;
                    self.mix_now = false;
                }
            }
            Phase::Mixing {
                from,
                to,
                start,
                length,
            } => {
                let progress = if length <= 0.0 || !decks[from].playing {
                    1.0
                } else {
                    ((decks[from].position - start) / length).clamp(0.0, 1.0)
                };
                let (a, b) = (side(from), side(to));
                actions.push(Action::Crossfader(a + (b - a) * progress as f32));
                if progress >= 1.0 {
                    actions.push(Action::Pause { deck: from });
                    self.phase = Phase::OnAir { deck: to };
                }
            }
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(path: &str, playing: bool, position: f64) -> DeckView {
        DeckView {
            path: Some(PathBuf::from(path)),
            loading: false,
            playing,
            position,
            duration: 200.0,
            audible: (1.0, 195.0),
            bpm: Some(120.0),
        }
    }

    #[test]
    fn plays_the_queue_and_mixes_into_the_next_track() {
        let s = AutomixSettings::default();
        let mut am = Automix {
            queue: vec!["a".into(), "b".into()],
            ..Automix::default()
        };
        let empty = [DeckView::default(), DeckView::default()];
        am.start(&empty, 0);

        // Load the first track on A, then start it at its intro.
        assert_eq!(
            am.tick(&empty, &s),
            vec![Action::Load {
                deck: 0,
                path: "a".into()
            }]
        );
        let decks = [loaded("a", false, 0.0), DeckView::default()];
        let actions = am.tick(&decks, &s);
        assert!(actions.contains(&Action::Seek {
            deck: 0,
            seconds: 1.0
        }));
        assert!(actions.contains(&Action::Play { deck: 0 }));
        assert_eq!(am.queue, vec![PathBuf::from("b")]);

        // While A plays, B is preloaded.
        let decks = [loaded("a", true, 10.0), DeckView::default()];
        assert_eq!(
            am.tick(&decks, &s),
            vec![Action::Load {
                deck: 1,
                path: "b".into()
            }]
        );
        let decks = [loaded("a", true, 20.0), loaded("b", false, 0.0)];
        assert!(am.tick(&decks, &s).is_empty(), "too early to mix");

        // 120 BPM: a bar is 2 s, 8 s fade → mix starts at 195 − 8 = 187 s.
        let decks = [loaded("a", true, 187.0), loaded("b", false, 0.0)];
        let actions = am.tick(&decks, &s);
        assert!(actions.contains(&Action::MatchTempo { deck: 1 }));
        assert!(actions.contains(&Action::Play { deck: 1 }));
        assert!(am.is_mixing());

        // Half way through the fade, the crossfader is centred.
        let decks = [loaded("a", true, 191.0), loaded("b", true, 5.0)];
        assert_eq!(am.tick(&decks, &s), vec![Action::Crossfader(0.0)]);

        let decks = [loaded("a", true, 195.0), loaded("b", true, 9.0)];
        let actions = am.tick(&decks, &s);
        assert!(actions.contains(&Action::Pause { deck: 0 }));
        assert_eq!(am.on_air(), Some(1));

        // Queue empty: automix stops when the last track ends.
        let decks = [loaded("a", false, 195.0), loaded("b", false, 200.0)];
        am.tick(&decks, &s);
        assert!(!am.is_enabled());
    }

    #[test]
    fn repeat_without_removing_cycles_the_queue() {
        let s = AutomixSettings {
            remove_played: false,
            repeat: true,
            ..AutomixSettings::default()
        };
        let mut am = Automix {
            queue: vec!["a".into(), "b".into()],
            ..Automix::default()
        };
        let picks: Vec<PathBuf> = (0..4).filter_map(|_| am.take_next(&s)).collect();
        assert_eq!(picks, ["a", "b", "a", "b"].map(PathBuf::from));
        assert_eq!(am.queue.len(), 2);
    }

    #[test]
    fn mix_now_and_cut() {
        let s = AutomixSettings {
            mix_type: MixType::Cut,
            ..AutomixSettings::default()
        };
        let mut am = Automix {
            queue: vec!["b".into()],
            ..Automix::default()
        };
        let decks = [loaded("a", true, 30.0), DeckView::default()];
        am.start(&decks, 0);
        am.tick(&decks, &s); // preload b
        am.mix_now();
        let decks = [loaded("a", true, 30.0), loaded("b", false, 0.0)];
        let actions = am.tick(&decks, &s);
        assert!(actions.contains(&Action::Play { deck: 1 }));
        assert!(
            !actions
                .iter()
                .any(|a| matches!(a, Action::MatchTempo { .. }))
        );
        let actions = am.tick(&decks, &s);
        assert!(actions.contains(&Action::Crossfader(1.0)));
        assert!(actions.contains(&Action::Pause { deck: 0 }));
    }
}
