//! Default keyboard map. Deck keys use Alt so they never clash with typing
//! in the search box; the left hand drives deck A, the right hand deck B.

use eframe::egui::{self, Key, Modifiers};
use ferrite_core::Command;

use crate::app::{FerriteApp, PadPage};

/// Keys of one deck, in the same order for A and B.
struct DeckKeys {
    play: Key,
    cue: Key,
    stop: Key,
    loop_toggle: Key,
    loop_half: Key,
    loop_double: Key,
    sync: Key,
    nudge_down: Key,
    nudge_up: Key,
    pitch_down: Key,
    pitch_up: Key,
    pitch_reset: Key,
    next_page: Key,
    pads: [Key; 8],
}

const DECK_KEYS: [DeckKeys; 2] = [
    DeckKeys {
        play: Key::Num1,
        cue: Key::Num2,
        stop: Key::Num3,
        loop_toggle: Key::Num4,
        loop_half: Key::Num5,
        loop_double: Key::Num6,
        sync: Key::Q,
        nudge_down: Key::W,
        nudge_up: Key::E,
        pitch_down: Key::R,
        pitch_up: Key::T,
        pitch_reset: Key::Y,
        next_page: Key::G,
        pads: [
            Key::A,
            Key::S,
            Key::D,
            Key::F,
            Key::Z,
            Key::X,
            Key::C,
            Key::V,
        ],
    },
    DeckKeys {
        play: Key::Num7,
        cue: Key::Num8,
        stop: Key::Num9,
        loop_toggle: Key::Num0,
        loop_half: Key::Minus,
        loop_double: Key::Equals,
        sync: Key::U,
        nudge_down: Key::I,
        nudge_up: Key::O,
        pitch_down: Key::P,
        pitch_up: Key::OpenBracket,
        pitch_reset: Key::CloseBracket,
        next_page: Key::Quote,
        pads: [
            Key::J,
            Key::K,
            Key::L,
            Key::Semicolon,
            Key::M,
            Key::Comma,
            Key::Period,
            Key::Slash,
        ],
    },
];

/// Shortcut list shown in the settings window.
pub const HELP: &[(&str, &str)] = &[
    ("Space / Enter", "Play / pause deck A / B"),
    ("Alt+1 / Alt+7", "Play / pause"),
    ("Alt+2 / Alt+8", "Cue"),
    ("Alt+3 / Alt+9", "Stop"),
    ("Alt+4 / Alt+0", "Auto loop on / off"),
    ("Alt+5 / Alt+-", "Halve the loop"),
    ("Alt+6 / Alt+=", "Double the loop"),
    ("Alt+Q / Alt+U", "Sync"),
    ("Alt+W, E / Alt+I, O", "Nudge slower / faster (hold)"),
    ("Alt+R, T / Alt+P, [", "Pitch down / up"),
    ("Alt+Y / Alt+]", "Reset pitch"),
    ("Alt+A S D F Z X C V", "Deck A pads 1–8"),
    ("Alt+J K L ; M , . /", "Deck B pads 1–8"),
    ("Alt+G / Alt+'", "Next pad page"),
    ("Ctrl+Left / Ctrl+Right", "Load the selected track on A / B"),
    ("Alt+Left / Alt+Right", "Move the crossfader"),
    ("Shift+Esc", "Settings"),
];

impl FerriteApp {
    pub(crate) fn keyboard_shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = |key: Key, modifiers: Modifiers| {
            ctx.input(|i| i.key_pressed(key) && i.modifiers.matches_exact(modifiers))
        };
        if pressed(Key::Escape, Modifiers::SHIFT) {
            self.settings_open = !self.settings_open;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if pressed(Key::Space, Modifiers::NONE) {
            self.send(Command::TogglePlay { deck: 0 });
        }
        if pressed(Key::Enter, Modifiers::NONE) {
            self.send(Command::TogglePlay { deck: 1 });
        }
        for (side, key) in [(0, Key::ArrowLeft), (1, Key::ArrowRight)] {
            if pressed(key, Modifiers::COMMAND)
                && let Some(path) = self.browser.selected_file.clone()
            {
                self.load_file(side, path, ctx);
            }
            if pressed(key, Modifiers::ALT) {
                let step = if side == 0 { -0.1 } else { 0.1 };
                self.crossfader = (self.crossfader + step).clamp(-1.0, 1.0);
                self.send(Command::SetCrossfader(self.crossfader));
            }
        }

        let alt = Modifiers::ALT;
        for (deck, keys) in DECK_KEYS.iter().enumerate() {
            if pressed(keys.play, alt) {
                self.send(Command::TogglePlay { deck });
            }
            if pressed(keys.cue, alt) {
                self.send(Command::Cue { deck });
            }
            if pressed(keys.stop, alt) {
                self.send(Command::Stop { deck });
            }
            let beats = self.decks[deck].loop_beats;
            if pressed(keys.loop_toggle, alt) {
                if self.snapshots[deck].active_loop.is_some() {
                    self.send(Command::ExitLoop { deck });
                } else {
                    self.send(Command::AutoLoop { deck, beats });
                }
            }
            for (key, factor) in [(keys.loop_half, 0.5), (keys.loop_double, 2.0)] {
                if pressed(key, alt) {
                    let beats = (beats * factor).clamp(1.0 / 32.0, 64.0);
                    self.decks[deck].loop_beats = beats;
                    if self.snapshots[deck].active_loop.is_some() {
                        self.send(Command::AutoLoop { deck, beats });
                    }
                }
            }
            if pressed(keys.sync, alt) {
                self.sync(deck);
            }
            // Nudge while held.
            let (down, up) = ctx.input(|i| {
                (
                    i.modifiers.alt && i.key_down(keys.nudge_down),
                    i.modifiers.alt && i.key_down(keys.nudge_up),
                )
            });
            match (down, up) {
                (true, false) => self.decks[deck].bend_request = -0.04,
                (false, true) => self.decks[deck].bend_request = 0.04,
                _ => {}
            }
            for (key, step) in [(keys.pitch_down, -0.001), (keys.pitch_up, 0.001)] {
                if pressed(key, alt) {
                    let pitch = self.pitch(deck) + step;
                    self.set_pitch(deck, pitch);
                }
            }
            if pressed(keys.pitch_reset, alt) {
                self.set_pitch(deck, 0.0);
            }
            if pressed(keys.next_page, alt) {
                self.decks[deck].pad_page = self.decks[deck].pad_page.next();
            }
            for (slot, key) in keys.pads.iter().enumerate() {
                if pressed(*key, alt) {
                    self.keyboard_pad(deck, slot);
                }
            }
        }
    }

    /// A pad pressed from the keyboard (momentary pages act as a tap).
    fn keyboard_pad(&mut self, deck: usize, slot: usize) {
        match self.decks[deck].pad_page {
            PadPage::HotCues => self.send(Command::HotCue { deck, slot }),
            PadPage::Loop => {
                let beats = crate::app::LOOP_PAD_SIZES[slot];
                self.send(Command::ExitLoop { deck });
                self.send(Command::AutoLoop { deck, beats });
                self.decks[deck].loop_beats = beats;
            }
            PadPage::Roll => {
                // No key-up tracking here: a tap toggles the roll.
                let beats = crate::app::ROLL_SIZES[slot];
                let on = !self.snapshots[deck].rolling;
                self.send(Command::LoopRoll { deck, beats, on });
            }
            PadPage::Jump => self.send(Command::BeatJump {
                deck,
                beats: crate::app::JUMP_SIZES[slot],
            }),
            PadPage::Sampler => {
                self.send(Command::SamplerPress(slot));
                self.send(Command::SamplerRelease(slot));
            }
            PadPage::KeyCue => {
                self.set_key_shift(deck, crate::app::KEYCUE_SHIFTS[slot]);
                self.send(Command::HotCue { deck, slot: 0 });
            }
        }
    }
}
