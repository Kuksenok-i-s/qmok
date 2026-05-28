use std::time::Instant;

pub struct Time {
    accumulated: f32,
    last_frame: Instant,
    pub playing: bool,
    pub elapsed: f32,
    pub delta: f32,
    pub frame: u64,
}

impl Time {
    /// Создаёт таймер; визуальное время идёт независимо от позиции аудио.
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            accumulated: 0.0,
            last_frame: now,
            playing: false,
            elapsed: 0.0,
            delta: 0.0,
            frame: 0,
        }
    }

    /// Обновляет визуальные elapsed/delta (всегда идут, в т.ч. на audio-pause).
    pub fn tick(&mut self) {
        const MAX_DELTA: f32 = 0.05;

        let now = Instant::now();
        self.delta = now
            .duration_since(self.last_frame)
            .as_secs_f32()
            .min(MAX_DELTA);
        self.accumulated += self.delta;
        self.elapsed = self.accumulated;
        self.last_frame = now;
        self.frame += 1;
    }

    /// Запускает или возобновляет воспроизведение.
    pub fn play(&mut self) {
        self.playing = true;
    }

    /// Ставит воспроизведение на паузу.
    pub fn pause(&mut self) {
        self.playing = false;
    }

    /// Сбрасывает время в начало и ставит на паузу.
    pub fn stop(&mut self) {
        self.set_elapsed(0.0);
        self.playing = false;
    }

    /// Устанавливает текущее время (например, при синхронизации с аудио).
    pub fn set_elapsed(&mut self, seconds: f32) {
        self.accumulated = seconds.max(0.0);
        self.elapsed = self.accumulated;
    }
}
