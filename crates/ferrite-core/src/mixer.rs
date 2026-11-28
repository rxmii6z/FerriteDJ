//! Two-deck mixer with crossfader and master volume.

use crate::deck::Deck;

/// Number of decks. Version 0.1 is a classic two-deck setup.
pub const DECK_COUNT: usize = 2;

#[derive(Debug)]
pub struct Mixer {
    pub decks: [Deck; DECK_COUNT],
    /// `-1.0` = full deck A, `0.0` = centre, `1.0` = full deck B.
    crossfader: f32,
    master: f32,
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            decks: Default::default(),
            crossfader: 0.0,
            master: 0.8,
        }
    }
}

impl Mixer {
    pub fn crossfader(&self) -> f32 {
        self.crossfader
    }

    pub fn set_crossfader(&mut self, value: f32) {
        self.crossfader = value.clamp(-1.0, 1.0);
    }

    pub fn master(&self) -> f32 {
        self.master
    }

    pub fn set_master(&mut self, value: f32) {
        self.master = value.clamp(0.0, 1.0);
    }

    /// Gains applied to decks A and B for the current crossfader position.
    ///
    /// Uses a constant-power curve so the perceived loudness stays even while
    /// fading from one deck to the other.
    pub fn crossfader_gains(&self) -> (f32, f32) {
        let x = (self.crossfader + 1.0) * 0.5; // 0..1
        let angle = x * std::f32::consts::FRAC_PI_2;
        (angle.cos(), angle.sin())
    }

    /// Renders the master output into `out` (interleaved stereo), overwriting it.
    pub fn render(&mut self, out: &mut [f32], output_rate: u32) {
        out.fill(0.0);
        let (gain_a, gain_b) = self.crossfader_gains();
        let [deck_a, deck_b] = &mut self.decks;
        deck_a.render_add(out, output_rate, gain_a);
        deck_b.render_add(out, output_rate, gain_b);
        for sample in out.iter_mut() {
            // Hard clip as a last-resort safety; a proper limiter comes later.
            *sample = (*sample * self.master).clamp(-1.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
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

    #[test]
    fn crossfader_extremes_isolate_decks() {
        let mut mixer = loaded_mixer(0.3, 0.6);
        let mut out = vec![0.0; 2];

        mixer.set_crossfader(-1.0);
        mixer.render(&mut out, 100);
        assert!((out[0] - 0.3).abs() < 1e-6);

        mixer.set_crossfader(1.0);
        mixer.render(&mut out, 100);
        assert!((out[0] - 0.6).abs() < 1e-6);
    }

    #[test]
    fn crossfader_centre_is_constant_power() {
        let mixer = Mixer::default();
        let (a, b) = mixer.crossfader_gains();
        assert!((a - b).abs() < 1e-6);
        assert!((a * a + b * b - 1.0).abs() < 1e-6);
    }

    #[test]
    fn output_is_clipped() {
        let mut mixer = loaded_mixer(1.0, 1.0);
        let mut out = vec![0.0; 2];
        mixer.render(&mut out, 100);
        assert_eq!(out[0], 1.0);
    }

    #[test]
    fn master_scales_output() {
        let mut mixer = loaded_mixer(0.5, 0.0);
        mixer.set_crossfader(-1.0);
        mixer.set_master(0.5);
        let mut out = vec![0.0; 2];
        mixer.render(&mut out, 100);
        assert!((out[0] - 0.25).abs() < 1e-6);
    }
}
