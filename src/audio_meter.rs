use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rodio::cpal::{FromSample, Sample as CpalSample};
use rodio::source::SeekError;
use rodio::{Sample, Source};

/// Сглаженный уровень громкости, общий для audio thread и renderer.
pub struct AudioMeter {
    block_peak: AtomicU32,
    smoothed: AtomicU32,
}

impl AudioMeter {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            block_peak: AtomicU32::new(0.0f32.to_bits()),
            smoothed: AtomicU32::new(0.0f32.to_bits()),
        })
    }

    fn push_amplitude(&self, value: f32) {
        let value = value.abs().clamp(0.0, 1.0);
        loop {
            let current = f32::from_bits(self.block_peak.load(Ordering::Relaxed));
            if value <= current {
                break;
            }
            if self
                .block_peak
                .compare_exchange_weak(
                    current.to_bits(),
                    value.to_bits(),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                )
                .is_ok()
            {
                break;
            }
        }
    }

    /// Возвращает сглаженный уровень 0..1 для текущего кадра.
    pub fn snapshot(&self, playing: bool) -> f32 {
        let peak = if playing {
            f32::from_bits(self.block_peak.swap(0.0f32.to_bits(), Ordering::Relaxed))
        } else {
            0.0
        };

        let prev = f32::from_bits(self.smoothed.load(Ordering::Relaxed));
        let attack = 0.28;
        let release = if playing { 0.90 } else { 0.84 };
        let smoothed = if peak > prev {
            prev * release + peak * attack
        } else {
            prev * release
        };

        let smoothed = smoothed.clamp(0.0, 1.0);
        self.smoothed.store(smoothed.to_bits(), Ordering::Relaxed);
        smoothed
    }
}

/// Прокси-источник: пропускает сэмплы в sink и обновляет AudioMeter.
pub struct MeteredSource<S> {
    inner: S,
    meter: Arc<AudioMeter>,
}

impl<S> MeteredSource<S> {
    pub fn new(inner: S, meter: Arc<AudioMeter>) -> Self {
        Self { inner, meter }
    }
}

impl<S> Iterator for MeteredSource<S>
where
    S: Source,
    S::Item: Sample,
    f32: FromSample<S::Item>,
{
    type Item = S::Item;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.inner.next()?;
        self.meter.push_amplitude(CpalSample::from_sample(sample));
        Some(sample)
    }
}

impl<S> Source for MeteredSource<S>
where
    S: Source,
    S::Item: Sample,
    f32: FromSample<S::Item>,
{
    fn channels(&self) -> u16 {
        self.inner.channels()
    }

    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }

    fn current_frame_len(&self) -> Option<usize> {
        self.inner.current_frame_len()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.inner.try_seek(pos)
    }
}
