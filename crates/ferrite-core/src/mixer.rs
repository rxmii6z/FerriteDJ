//! Two-deck mixer: channel strips (trim, EQ, filter / colour FX), effect
//! slots, headphone cue bus, crossfader, sampler, master effects and limiter.
//!
//! Signal flow for each deck:
//!
//! ```text
//! deck → auto gain → trim/EQ/filter → colour FX → FX slots ─┬─ PFL → cue bus
//!                                                           └─ fader → crossfader → master
//! ```
//!
//! then `master + sampler → master FX → master volume → limiter`.

use crate::deck::Deck;
use crate::dsp::ChannelStrip;
use crate::effects::{AudioEffect, FxContext};
use crate::sampler::Sampler;

/// Number of decks. A classic two-deck setup for now.
pub const DECK_COUNT: usize = 2;

/// Effect slots per deck (and on the master).
pub const FX_SLOTS: usize = 3;

/// Frames pre-allocated for the per-deck work buffer.
const PREALLOCATED_FRAMES: usize = 8_192;

/// Filter knob dead zone, within which colour effects are bypassed.
const COLOR_DEAD_ZONE: f32 = 0.02;

/// How the master and the headphone cue reach the sound card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum OutputMode {
    /// Master on outputs 1/2, no headphones.
    #[default]
    MasterOnly,
    /// Master on outputs 1/2, headphones on outputs 3/4 (4-channel cards).
    MasterAndHeadphones,
    /// Master (mono) on the left output, headphones (mono) on the right one,
    /// for a stereo card and a Y splitter cable.
    MonoSplit,
}

impl OutputMode {
    pub const ALL: [OutputMode; 3] = [
        OutputMode::MasterOnly,
        OutputMode::MasterAndHeadphones,
        OutputMode::MonoSplit,
    ];

    pub fn name(self) -> &'static str {
        match self {
            OutputMode::MasterOnly => "Master only",
            OutputMode::MasterAndHeadphones => "Master 1/2 + headphones 3/4",
            OutputMode::MonoSplit => "Mono split (master L, headphones R)",
        }
    }

    /// Output channels this mode needs.
    pub fn channels(self) -> u16 {
        match self {
            OutputMode::MasterAndHeadphones => 4,
            _ => 2,
        }
    }

    pub fn has_headphones(self) -> bool {
        self != OutputMode::MasterOnly
    }
}

/// Shape of the crossfader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum CrossfaderCurve {
    /// Constant power: smooth blends.
    #[default]
    Smooth,
    /// Both decks at full volume in the middle, fading on the outer halves.
    Full,
    /// Very sharp cut at the edges, for scratching.
    Cut,
}

impl CrossfaderCurve {
    pub const ALL: [CrossfaderCurve; 3] = [
        CrossfaderCurve::Smooth,
        CrossfaderCurve::Full,
        CrossfaderCurve::Cut,
    ];

    pub fn name(self) -> &'static str {
        match self {
            CrossfaderCurve::Smooth => "Smooth",
            CrossfaderCurve::Full => "Full",
            CrossfaderCurve::Cut => "Scratch",
        }
    }

    /// Gains of decks A and B for `x` in `0.0 (A) ..= 1.0 (B)`.
    pub fn gains(self, x: f32) -> (f32, f32) {
        let x = x.clamp(0.0, 1.0);
        match self {
            CrossfaderCurve::Smooth => {
                let angle = x * std::f32::consts::FRAC_PI_2;
                (angle.cos(), angle.sin())
            }
            CrossfaderCurve::Full => (((1.0 - x) * 2.0).min(1.0), (x * 2.0).min(1.0)),
            CrossfaderCurve::Cut => {
                const EDGE: f32 = 0.04;
                (((1.0 - x) / EDGE).min(1.0), (x / EDGE).min(1.0))
            }
        }
    }
}

/// Which effect rack a command addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FxTarget {
    Deck(usize),
    Master,
}

#[derive(Debug, Default)]
pub struct FxSlot {
    effect: Option<Box<dyn AudioEffect>>,
    enabled: bool,
}

impl FxSlot {
    fn process(&mut self, buf: &mut [f32], ctx: &FxContext) {
        if self.enabled
            && let Some(fx) = &mut self.effect
        {
            fx.process(buf, ctx);
        }
    }
}

/// Fast-attack peak limiter that keeps the master below 0 dBFS.
#[derive(Debug, Clone, Copy)]
struct Limiter {
    gain: f32,
    /// Lowest gain applied during the last buffer.
    min_gain: f32,
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            gain: 1.0,
            min_gain: 1.0,
        }
    }
}

impl Limiter {
    const THRESHOLD: f32 = 0.98;

    fn process(&mut self, buf: &mut [f32], rate: u32) {
        let release = 1.0 - (-1.0 / (0.15 * rate.max(1) as f32)).exp();
        self.min_gain = 1.0;
        for frame in buf.as_chunks_mut::<2>().0 {
            let peak = frame[0].abs().max(frame[1].abs());
            let target = if peak > Self::THRESHOLD {
                Self::THRESHOLD / peak
            } else {
                1.0
            };
            self.gain += (1.0 - self.gain) * release;
            self.gain = self.gain.min(target);
            self.min_gain = self.min_gain.min(self.gain);
            for s in frame {
                *s = (*s * self.gain).clamp(-1.0, 1.0);
            }
        }
    }
}

#[derive(Debug)]
pub struct Mixer {
    pub decks: [Deck; DECK_COUNT],
    pub strips: [ChannelStrip; DECK_COUNT],
    pub sampler: Sampler,
    fx: [[FxSlot; FX_SLOTS]; DECK_COUNT],
    master_fx: [FxSlot; FX_SLOTS],
    color_fx: [Option<Box<dyn AudioEffect>>; DECK_COUNT],
    filter: [f32; DECK_COUNT],
    /// Linear auto-gain factor per deck.
    auto_gain: [f32; DECK_COUNT],
    pfl: [bool; DECK_COUNT],
    headphone_volume: f32,
    /// `0.0` = cue only, `1.0` = master only.
    headphone_mix: f32,
    /// `-1.0` = full deck A, `0.0` = centre, `1.0` = full deck B.
    crossfader: f32,
    curve: CrossfaderCurve,
    /// Reversed crossfader.
    hamster: bool,
    master: f32,
    limiter: Limiter,
    /// Post-fader peak of each channel for the last buffer.
    channel_peaks: [f32; DECK_COUNT],
    work: Vec<f32>,
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new(Sampler::new(Vec::new()))
    }
}

impl Mixer {
    pub fn new(sampler: Sampler) -> Self {
        Self {
            decks: Default::default(),
            strips: Default::default(),
            sampler,
            fx: Default::default(),
            master_fx: Default::default(),
            color_fx: Default::default(),
            filter: [0.0; DECK_COUNT],
            auto_gain: [1.0; DECK_COUNT],
            pfl: [false; DECK_COUNT],
            headphone_volume: 0.8,
            headphone_mix: 0.0,
            crossfader: 0.0,
            curve: CrossfaderCurve::Smooth,
            hamster: false,
            master: 0.8,
            limiter: Limiter::default(),
            channel_peaks: [0.0; DECK_COUNT],
            work: vec![0.0; PREALLOCATED_FRAMES * 2],
        }
    }

    // ------------------------------------------------------------ levels

    pub fn crossfader(&self) -> f32 {
        self.crossfader
    }

    pub fn set_crossfader(&mut self, value: f32) {
        self.crossfader = value.clamp(-1.0, 1.0);
    }

    pub fn set_crossfader_curve(&mut self, curve: CrossfaderCurve) {
        self.curve = curve;
    }

    pub fn set_hamster(&mut self, on: bool) {
        self.hamster = on;
    }

    pub fn master(&self) -> f32 {
        self.master
    }

    pub fn set_master(&mut self, value: f32) {
        self.master = value.clamp(0.0, 1.0);
    }

    /// Auto-gain correction of a deck, in dB (`0.0` disables it).
    pub fn set_auto_gain_db(&mut self, deck: usize, db: f32) {
        if let Some(g) = self.auto_gain.get_mut(deck) {
            *g = 10f32.powf(db.clamp(-24.0, 24.0) / 20.0);
        }
    }

    pub fn set_pfl(&mut self, deck: usize, on: bool) {
        if let Some(p) = self.pfl.get_mut(deck) {
            *p = on;
        }
    }

    pub fn set_headphone_volume(&mut self, value: f32) {
        self.headphone_volume = value.clamp(0.0, 1.0);
    }

    pub fn set_headphone_mix(&mut self, value: f32) {
        self.headphone_mix = value.clamp(0.0, 1.0);
    }

    pub fn channel_peak(&self, deck: usize) -> f32 {
        self.channel_peaks.get(deck).copied().unwrap_or(0.0)
    }

    /// Gain reduction applied by the limiter in the last buffer, in dB
    /// (`0.0` when idle).
    pub fn limiter_reduction_db(&self) -> f32 {
        -20.0 * self.limiter.min_gain.max(1e-6).log10()
    }

    /// Gains applied to decks A and B for the current crossfader position.
    pub fn crossfader_gains(&self) -> (f32, f32) {
        let mut x = (self.crossfader + 1.0) * 0.5;
        if self.hamster {
            x = 1.0 - x;
        }
        self.curve.gains(x)
    }

    // ------------------------------------------------------------ effects

    fn rack(&mut self, target: FxTarget) -> Option<&mut [FxSlot; FX_SLOTS]> {
        match target {
            FxTarget::Deck(deck) => self.fx.get_mut(deck),
            FxTarget::Master => Some(&mut self.master_fx),
        }
    }

    /// Puts an effect in a slot, returning the previous one so it can be
    /// freed off the audio thread.
    pub fn set_effect(
        &mut self,
        target: FxTarget,
        slot: usize,
        effect: Option<Box<dyn AudioEffect>>,
    ) -> Option<Box<dyn AudioEffect>> {
        match self.rack(target).and_then(|r| r.get_mut(slot)) {
            Some(s) => std::mem::replace(&mut s.effect, effect),
            None => effect,
        }
    }

    pub fn set_effect_enabled(&mut self, target: FxTarget, slot: usize, on: bool) {
        if let Some(s) = self.rack(target).and_then(|r| r.get_mut(slot)) {
            if on
                && !s.enabled
                && let Some(fx) = &mut s.effect
            {
                fx.reset();
            }
            s.enabled = on;
        }
    }

    pub fn set_effect_param(&mut self, target: FxTarget, slot: usize, index: usize, value: f32) {
        if let Some(fx) = self
            .rack(target)
            .and_then(|r| r.get_mut(slot))
            .and_then(|s| s.effect.as_mut())
        {
            fx.set_param(index, value);
        }
    }

    /// Replaces the filter knob's effect (`None` = plain filter). Returns the
    /// previous effect.
    pub fn set_color_fx(
        &mut self,
        deck: usize,
        effect: Option<Box<dyn AudioEffect>>,
    ) -> Option<Box<dyn AudioEffect>> {
        let Some(slot) = self.color_fx.get_mut(deck) else {
            return effect;
        };
        let old = std::mem::replace(slot, effect);
        let value = self.filter[deck];
        self.set_filter(deck, value);
        old
    }

    /// Filter knob, `-1.0..=1.0`: drives the filter, or the amount of the
    /// colour effect when one is selected.
    pub fn set_filter(&mut self, deck: usize, value: f32) {
        let Some(stored) = self.filter.get_mut(deck) else {
            return;
        };
        let value = value.clamp(-1.0, 1.0);
        let was_bypassed = stored.abs() <= COLOR_DEAD_ZONE;
        *stored = value;
        match &mut self.color_fx[deck] {
            Some(fx) => {
                self.strips[deck].set_filter(0.0);
                if was_bypassed && value.abs() > COLOR_DEAD_ZONE {
                    fx.reset();
                }
                fx.set_param(0, value.abs());
                // Left of centre picks the effect's darker / slower setting.
                fx.set_param(1, if value < 0.0 { 0.35 } else { 0.65 });
            }
            None => self.strips[deck].set_filter(value),
        }
    }

    // ------------------------------------------------------------ render

    /// Renders the master into `master` and, if given, the headphone mix into
    /// `cue` (both interleaved stereo of the same length), overwriting them.
    pub fn render(&mut self, master: &mut [f32], mut cue: Option<&mut [f32]>, output_rate: u32) {
        master.fill(0.0);
        if let Some(cue) = cue.as_deref_mut() {
            cue.fill(0.0);
        }
        if self.work.len() < master.len() {
            // Only if the backend suddenly asks for a much bigger buffer.
            self.work.resize(master.len(), 0.0);
        }
        let (gain_a, gain_b) = self.crossfader_gains();

        for (i, xf_gain) in [gain_a, gain_b].into_iter().enumerate() {
            let work = &mut self.work[..master.len()];
            work.fill(0.0);
            let deck = &mut self.decks[i];
            deck.render_add(work, output_rate, self.auto_gain[i]);
            self.strips[i].process(work, output_rate);

            let ctx = FxContext {
                sample_rate: output_rate,
                beat_secs: deck
                    .grid()
                    .map(|g| g.beat_secs() / f64::from(1.0 + deck.pitch()).max(0.1)),
            };
            if self.filter[i].abs() > COLOR_DEAD_ZONE
                && let Some(fx) = &mut self.color_fx[i]
            {
                fx.process(work, &ctx);
            }
            for slot in &mut self.fx[i] {
                slot.process(work, &ctx);
            }

            if self.pfl[i]
                && let Some(cue) = cue.as_deref_mut()
            {
                for (dst, src) in cue.iter_mut().zip(work.iter()) {
                    *dst += src;
                }
            }

            let fader = deck.volume();
            let mut peak = 0.0_f32;
            for (dst, src) in master.iter_mut().zip(work.iter()) {
                let s = src * fader;
                peak = peak.max(s.abs());
                *dst += s * xf_gain;
            }
            self.channel_peaks[i] = peak;
        }

        // The sampler goes straight to master, unaffected by the crossfader.
        self.sampler.render_add(master, output_rate);

        let master_ctx = FxContext {
            sample_rate: output_rate,
            beat_secs: self.master_beat_secs(),
        };
        for slot in &mut self.master_fx {
            slot.process(master, &master_ctx);
        }
        for sample in master.iter_mut() {
            *sample *= self.master;
        }
        self.limiter.process(master, output_rate);

        if let Some(cue) = cue {
            let mix = self.headphone_mix;
            for (c, m) in cue.iter_mut().zip(master.iter()) {
                *c = ((*c * (1.0 - mix) + m * mix) * self.headphone_volume).clamp(-1.0, 1.0);
            }
        }
    }

    /// Beat length of the deck that is most "on air", for master effects.
    fn master_beat_secs(&self) -> Option<f64> {
        let (a, b) = self.crossfader_gains();
        let order = if a * self.decks[0].volume() >= b * self.decks[1].volume() {
            [0, 1]
        } else {
            [1, 0]
        };
        order.into_iter().find_map(|i| {
            let deck = &self.decks[i];
            if !deck.is_playing() {
                return None;
            }
            deck.grid()
                .map(|g| g.beat_secs() / f64::from(1.0 + deck.pitch()).max(0.1))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::effects::EffectKind;
    use crate::track::Track;

    fn loaded_mixer(a: f32, b: f32) -> Mixer {
        let mut mixer = Mixer::default();
        mixer.set_master(1.0);
        for (deck, value) in mixer.decks.iter_mut().zip([a, b]) {
            deck.load(Arc::new(Track::from_stereo(vec![value; 200], 100, "t")));
            deck.play();
        }
        mixer
    }

    fn render(mixer: &mut Mixer, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        mixer.render(&mut out, None, 100);
        out
    }

    #[test]
    fn crossfader_extremes_isolate_decks() {
        let mut mixer = loaded_mixer(0.3, 0.6);
        mixer.set_crossfader(-1.0);
        assert!((render(&mut mixer, 1)[0] - 0.3).abs() < 1e-6);
        mixer.set_crossfader(1.0);
        assert!((render(&mut mixer, 1)[0] - 0.6).abs() < 1e-6);
        mixer.set_hamster(true);
        assert!((render(&mut mixer, 1)[0] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn crossfader_curves() {
        let (a, b) = CrossfaderCurve::Smooth.gains(0.5);
        assert!((a * a + b * b - 1.0).abs() < 1e-6);
        assert_eq!(CrossfaderCurve::Full.gains(0.5), (1.0, 1.0));
        assert_eq!(CrossfaderCurve::Full.gains(0.75), (0.5, 1.0));
        let (a, b) = CrossfaderCurve::Cut.gains(0.1);
        assert_eq!((a, b), (1.0, 1.0));
        assert_eq!(CrossfaderCurve::Cut.gains(0.0), (1.0, 0.0));
    }

    #[test]
    fn limiter_keeps_master_below_full_scale() {
        let mut mixer = loaded_mixer(1.0, 1.0);
        mixer.set_crossfader_curve(CrossfaderCurve::Full);
        let out = render(&mut mixer, 50);
        assert!(out.iter().all(|s| s.abs() <= Limiter::THRESHOLD + 1e-6));
        assert!(mixer.limiter_reduction_db() > 5.0);
    }

    #[test]
    fn master_scales_output() {
        let mut mixer = loaded_mixer(0.5, 0.0);
        mixer.set_crossfader(-1.0);
        mixer.set_master(0.5);
        assert!((render(&mut mixer, 1)[0] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn channel_fader_and_peaks() {
        let mut mixer = loaded_mixer(0.5, 0.25);
        mixer.decks[0].set_volume(0.5);
        mixer.set_crossfader(-1.0);
        let out = render(&mut mixer, 2);
        assert!((out[0] - 0.25).abs() < 1e-6);
        // Peaks are post-fader, pre-crossfader.
        assert!((mixer.channel_peak(0) - 0.25).abs() < 1e-6);
        assert!((mixer.channel_peak(1) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn pfl_feeds_headphones_pre_fader() {
        let mut mixer = loaded_mixer(0.5, 0.25);
        mixer.decks[0].set_volume(0.0);
        mixer.set_headphone_volume(1.0);
        mixer.set_pfl(0, true);
        let mut master = vec![0.0; 2];
        let mut cue = vec![0.0; 2];
        mixer.render(&mut master, Some(&mut cue), 100);
        assert!((cue[0] - 0.5).abs() < 1e-6, "cue {}", cue[0]);

        // Full mix knob: headphones hear the master.
        mixer.set_headphone_mix(1.0);
        mixer.render(&mut master, Some(&mut cue), 100);
        assert!((cue[0] - master[0]).abs() < 1e-6);
    }

    #[test]
    fn auto_gain_scales_the_deck() {
        let mut mixer = loaded_mixer(0.25, 0.0);
        mixer.set_crossfader(-1.0);
        mixer.set_auto_gain_db(0, 20.0 * 2f32.log10());
        assert!((render(&mut mixer, 1)[0] - 0.5).abs() < 1e-5);
    }

    #[test]
    fn effect_slots_process_only_when_enabled() {
        let mut mixer = loaded_mixer(0.5, 0.0);
        mixer.set_crossfader(-1.0);
        let mut fx = EffectKind::Distortion.create(100);
        fx.set_param(0, 1.0);
        assert!(mixer.set_effect(FxTarget::Deck(0), 0, Some(fx)).is_none());
        let dry = render(&mut mixer, 1)[0];
        assert!((dry - 0.5).abs() < 1e-6);
        mixer.set_effect_enabled(FxTarget::Deck(0), 0, true);
        let wet = render(&mut mixer, 1)[0];
        assert!((wet - dry).abs() > 1e-3, "effect had no effect");
        // Out-of-range slots hand the effect straight back.
        let back = mixer.set_effect(FxTarget::Deck(9), 0, Some(EffectKind::Echo.create(100)));
        assert!(back.is_some());
    }

    #[test]
    fn color_fx_replaces_the_filter() {
        let mut mixer = loaded_mixer(0.5, 0.0);
        mixer.set_crossfader(-1.0);
        mixer.set_filter(0, 1.0);
        mixer.set_color_fx(0, Some(EffectKind::Distortion.create(100)));
        let out = render(&mut mixer, 1)[0];
        assert!((out - 0.5).abs() > 1e-3);
        // Centred knob bypasses the colour effect.
        mixer.set_filter(0, 0.0);
        assert!((render(&mut mixer, 1)[0] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn sampler_ignores_crossfader() {
        let pad = Arc::new(Track::from_stereo(vec![0.4; 20], 100, "pad"));
        let mut mixer = Mixer::new(Sampler::new(vec![pad]));
        mixer.set_master(1.0);
        mixer.sampler.set_volume(1.0);
        mixer.sampler.trigger(0);
        mixer.set_crossfader(1.0);
        assert!((render(&mut mixer, 1)[0] - 0.4).abs() < 1e-6);
    }
}
