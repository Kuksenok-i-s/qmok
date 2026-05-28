use crate::effects::EffectKind;
use crate::settings::PlayerSettings;
use crate::track_meta::DEFAULT_BPM;

/// Параметры кадра для effect/post-process (сглаженные time + meter + tempo).
#[derive(Clone, Copy, Debug)]
pub struct VisualFrame {
    pub time: f32,
    pub audio_level: f32,
    pub bpm: f32,
}

impl Default for VisualFrame {
    fn default() -> Self {
        Self {
            time: 0.0,
            audio_level: 0.0,
            bpm: DEFAULT_BPM,
        }
    }
}

/// Сглаживает входы шейдера; допускает небольшое отставание от «сырых» значений.
#[derive(Clone, Copy, Debug)]
pub struct VisualSmoother {
    time: f32,
    audio_level: f32,
}

impl VisualSmoother {
    /// ~150 ms: заметно гасит рывки, но не «вязнет».
    const TIME_LAG_SECS: f32 = 0.15;
    /// ~100 ms для meter из core (~16 ms).
    const AUDIO_LAG_SECS: f32 = 0.10;

    pub fn new() -> Self {
        Self {
            time: 0.0,
            audio_level: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.time = 0.0;
        self.audio_level = 0.0;
    }

    pub fn update(&mut self, target_time: f32, target_audio: f32, delta: f32) {
        let time_blend = smooth_alpha(delta, Self::TIME_LAG_SECS);
        self.time += (target_time - self.time) * time_blend;

        let audio_blend = smooth_alpha(delta, Self::AUDIO_LAG_SECS);
        self.audio_level += (target_audio - self.audio_level) * audio_blend;
        self.audio_level = self.audio_level.clamp(0.0, 1.0);
    }

    pub fn frame(&self, bpm: f32) -> VisualFrame {
        VisualFrame {
            time: self.time,
            audio_level: self.audio_level,
            bpm,
        }
    }
}

impl Default for VisualSmoother {
    fn default() -> Self {
        Self::new()
    }
}

fn smooth_alpha(delta: f32, time_constant: f32) -> f32 {
    if time_constant <= f32::EPSILON {
        return 1.0;
    }
    1.0 - (-delta / time_constant).exp()
}

const MIN_BPM: f32 = 40.0;
const MAX_BPM: f32 = 220.0;

/// Комфортный потолок `time * speed * factor` при 120 BPM и intensity ≈ 1.
const BASE_MAX_RATE: f32 = 1.6;

/// Множитель фазы эффекта от intensity (без audio_level).
fn effect_time_factor(settings: &PlayerSettings, effect: EffectKind) -> f32 {
    match effect {
        EffectKind::BlurredGradient => 0.5 + settings.intensity * 0.5,
        EffectKind::Plasma => 0.8 + settings.intensity,
        EffectKind::NoiseFlow => 0.4 + settings.intensity * 0.8,
    }
}

/// Возвращает `speed` для uniform с учётом cap по BPM трека.
pub fn capped_effect_speed(settings: &PlayerSettings, effect: EffectKind, bpm: f32) -> f32 {
    let tempo_scale = bpm.clamp(MIN_BPM, MAX_BPM) / DEFAULT_BPM;
    let factor = effect_time_factor(settings, effect);
    let raw_rate = settings.speed * factor;
    let max_rate = tempo_scale * BASE_MAX_RATE;

    if raw_rate <= max_rate || factor <= f32::EPSILON {
        settings.speed
    } else {
        settings.speed * (max_rate / raw_rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::PlayerSettings;

    #[test]
    fn smoother_converges_toward_target() {
        let mut smoother = VisualSmoother::new();
        for _ in 0..120 {
            smoother.update(10.0, 0.8, 1.0 / 60.0);
        }
        assert!((smoother.time - 10.0).abs() < 0.05);
        assert!((smoother.audio_level - 0.8).abs() < 0.05);
    }

    #[test]
    fn smooth_alpha_is_bounded() {
        let a = smooth_alpha(1.0 / 60.0, 0.15);
        assert!(a > 0.0 && a < 1.0);
    }

    #[test]
    fn no_cap_at_default_intensity() {
        let settings = PlayerSettings {
            intensity: 1.0,
            ..PlayerSettings::default()
        };
        assert_eq!(
            capped_effect_speed(&settings, EffectKind::BlurredGradient, 120.0),
            1.0
        );
    }

    #[test]
    fn caps_high_intensity_plasma() {
        let settings = PlayerSettings {
            effect: EffectKind::Plasma,
            intensity: 2.0,
            ..PlayerSettings::default()
        };
        let speed = capped_effect_speed(&settings, EffectKind::Plasma, 120.0);
        assert!(speed < 1.0);
        let factor = 0.8 + settings.intensity;
        assert!((speed * factor - 1.6).abs() < 0.01);
    }

    #[test]
    fn faster_tempo_allows_higher_rate() {
        let settings = PlayerSettings {
            effect: EffectKind::Plasma,
            intensity: 2.0,
            ..PlayerSettings::default()
        };
        let at_120 = capped_effect_speed(&settings, EffectKind::Plasma, 120.0);
        let at_180 = capped_effect_speed(&settings, EffectKind::Plasma, 180.0);
        assert!(at_180 > at_120);
    }
}
