use crate::effects::EffectKind;

/// Настройки визуального плеера, общие для UI, renderer и клавиатуры.
#[derive(Debug, Clone)]
pub struct PlayerSettings {
    pub effect: EffectKind,
    pub intensity: f32,
    pub speed: f32,
    pub blur: f32,
    pub glow: f32,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            effect: EffectKind::BlurredGradient,
            intensity: 1.0,
            speed: 1.0,
            blur: 0.0,
            glow: 0.0,
        }
    }
}

impl PlayerSettings {
    /// Увеличивает intensity на 0.1, максимум 2.0.
    pub fn increase_intensity(&mut self) {
        self.intensity = (self.intensity + 0.1).min(2.0);
    }

    /// Уменьшает intensity на 0.1, минимум 0.1.
    pub fn decrease_intensity(&mut self) {
        self.intensity = (self.intensity - 0.1).max(0.1);
    }

    /// Переключает на следующий эффект по кругу.
    pub fn next_effect(&mut self) {
        self.effect = self.effect.next();
    }

    /// Переключает на предыдущий эффект по кругу.
    pub fn prev_effect(&mut self) {
        self.effect = self.effect.prev();
    }
}
