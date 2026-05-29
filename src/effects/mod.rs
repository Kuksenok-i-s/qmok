#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectKind {
    ConcentricBloom,
    BlurredGradient,
    Plasma,
    NoiseFlow,
}

impl EffectKind {
    pub const ALL: [EffectKind; 4] = [
        EffectKind::ConcentricBloom,
        EffectKind::BlurredGradient,
        EffectKind::Plasma,
        EffectKind::NoiseFlow,
    ];

    /// Возвращает следующий эффект по кругу из списка `ALL`.
    pub fn next(self) -> Self {
        let idx = Self::ALL
            .iter()
            .position(|effect| *effect == self)
            .unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    /// Возвращает предыдущий эффект по кругу из списка `ALL`.
    pub fn prev(self) -> Self {
        let idx = Self::ALL
            .iter()
            .position(|effect| *effect == self)
            .unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    /// Возвращает WGSL-исходник шейдера, встроенный в бинарь через `include_str!`.
    pub fn shader_source(self) -> &'static str {
        match self {
            EffectKind::ConcentricBloom => include_str!("concentric_bloom.wgsl"),
            EffectKind::BlurredGradient => include_str!("blurred_gradient.wgsl"),
            EffectKind::Plasma => include_str!("plasma.wgsl"),
            EffectKind::NoiseFlow => include_str!("noise_flow.wgsl"),
        }
    }

    /// Человекочитаемое имя эффекта для UI (подзаголовок плеера, overlay очереди).
    pub fn name(self) -> &'static str {
        match self {
            EffectKind::ConcentricBloom => "Concentric Bloom",
            EffectKind::BlurredGradient => "Blurred Gradient",
            EffectKind::Plasma => "Plasma",
            EffectKind::NoiseFlow => "Noise Flow",
        }
    }
}
