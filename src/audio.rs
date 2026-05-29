use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as AnyhowContext, Result};
use rodio::source::SeekError;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};

use crate::audio_meter::{AudioMeter, MeteredSource};
use crate::track_meta;

/// Воспроизведение аудиофайла через rodio.
pub struct AudioPlayer {
    _stream: OutputStream,
    stream_handle: OutputStreamHandle,
    sink: Option<Sink>,
    track_path: Option<PathBuf>,
    track_name: String,
    track_title: Option<String>,
    track_artist: Option<String>,
    duration: f32,
    position: f32,
    playing: bool,
    sample_rate: u32,
    channels: u16,
    /// Смещение в файле: ненулевое после reload с предварительным seek в декодере.
    segment_start_position: f32,
    meter: Arc<AudioMeter>,
    volume: f32,
    bpm: f32,
}

impl AudioPlayer {
    pub fn new() -> Result<Self> {
        let (stream, stream_handle) =
            OutputStream::try_default().context("Failed to open default audio output")?;

        Ok(Self {
            _stream: stream,
            stream_handle,
            sink: None,
            track_path: None,
            track_name: String::from("no track"),
            track_title: None,
            track_artist: None,
            duration: 0.0,
            position: 0.0,
            playing: false,
            sample_rate: 0,
            channels: 0,
            segment_start_position: 0.0,
            meter: AudioMeter::new(),
            volume: 0.85,
            bpm: track_meta::DEFAULT_BPM,
        })
    }

    pub fn track_name(&self) -> &str {
        &self.track_name
    }

    /// Заголовок из тегов (если есть).
    pub fn track_title(&self) -> Option<&str> {
        self.track_title.as_deref()
    }

    /// Исполнитель из тегов (если есть).
    pub fn track_artist(&self) -> Option<&str> {
        self.track_artist.as_deref()
    }

    pub fn has_track(&self) -> bool {
        self.track_path.is_some()
    }

    pub fn duration(&self) -> f32 {
        self.duration
    }

    pub fn position(&self) -> f32 {
        self.position
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn meter_level(&self, playing: bool) -> f32 {
        self.meter.snapshot(playing)
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn bpm(&self) -> f32 {
        self.bpm
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        if let Some(sink) = &self.sink {
            sink.set_volume(self.volume);
        }
    }

    /// Синхронизирует позицию с реальным состоянием audio sink.
    pub fn update(&mut self) -> bool {
        if !self.has_track() {
            return false;
        }

        self.sync_position_from_sink();

        let finished = self.playing
            && self
                .sink
                .as_ref()
                .is_some_and(|sink| sink.empty() && self.position > 0.0);

        if finished {
            if self.duration <= 0.0 || self.position > self.duration {
                self.duration = self.position;
            }
            self.playing = false;
        }

        finished
    }

    pub fn load<P: AsRef<Path>>(&mut self, path: P) -> Result<()> {
        let path = path.as_ref().to_path_buf();
        self.stop_sink();

        let file = File::open(&path)
            .with_context(|| format!("Failed to open audio file: {}", path.display()))?;
        let source = Decoder::new(BufReader::new(file))
            .with_context(|| format!("Unsupported or broken audio file: {}", path.display()))?;

        self.duration = source
            .total_duration()
            .map(|duration| duration.as_secs_f32())
            .unwrap_or(0.0);

        let sink = self.build_sink(source, 0.0, false)?;
        self.segment_start_position = 0.0;
        self.position = 0.0;
        self.playing = false;

        if self.duration <= 0.0 {
            self.duration = self.position;
        }

        self.track_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("track")
            .to_string();
        let meta = track_meta::read_meta(&path);
        self.bpm = meta.bpm;
        self.track_title = meta.title;
        self.track_artist = meta.artist;
        self.track_path = Some(path);
        self.sink = Some(sink);
        Ok(())
    }

    pub fn play(&mut self) -> Result<()> {
        if self.sink.is_none() {
            self.reload_sink_at(self.position, true)?;
        } else if let Some(sink) = &self.sink {
            sink.play();
            self.playing = true;
            self.sync_position_from_sink();
        }
        Ok(())
    }

    pub fn pause(&mut self) {
        self.sync_position_from_sink();
        if let Some(sink) = &self.sink {
            sink.pause();
        }
        self.playing = false;
    }

    pub fn seek(&mut self, position: f32) -> Result<()> {
        if !self.has_track() {
            return Ok(());
        }

        let position = if self.duration > 0.0 {
            position.clamp(0.0, self.duration)
        } else {
            position.max(0.0)
        };

        if let Some(sink) = &self.sink {
            match sink.try_seek(Duration::from_secs_f32(position)) {
                Ok(()) => {
                    // get_pos() после try_seek — абсолютная позиция в файле.
                    self.segment_start_position = 0.0;
                    self.position = position;
                    if !self.playing {
                        sink.pause();
                    }
                    return Ok(());
                }
                Err(SeekError::NotSupported { .. }) => {}
                Err(err) => {
                    return Err(anyhow::anyhow!("seek failed: {err}"));
                }
            }
        }

        let playing = self.playing;
        self.stop_sink();
        self.reload_sink_at(position, playing)?;
        Ok(())
    }

    fn stop_sink(&mut self) {
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
    }

    fn reload_sink_at(&mut self, position: f32, playing: bool) -> Result<()> {
        let Some(path) = self.track_path.clone() else {
            return Ok(());
        };

        let file = File::open(&path)
            .with_context(|| format!("Failed to reopen audio file: {}", path.display()))?;
        let source = Decoder::new(BufReader::new(file))
            .with_context(|| format!("Failed to decode audio file: {}", path.display()))?;

        let sink = self.build_sink(source, position, playing)?;
        self.segment_start_position = position;
        self.position = position;
        self.playing = playing;
        self.sink = Some(sink);
        Ok(())
    }

    fn build_sink(
        &mut self,
        mut source: Decoder<BufReader<File>>,
        position: f32,
        playing: bool,
    ) -> Result<Sink> {
        self.sample_rate = source.sample_rate();
        self.channels = source.channels();

        if position > 0.0 {
            source
                .try_seek(Duration::from_secs_f32(position))
                .map_err(|err| anyhow::anyhow!("Failed to seek in audio file: {err}"))?;
        }
        let source = MeteredSource::new(source, self.meter.clone());

        let sink = Sink::try_new(&self.stream_handle).context("Failed to create audio sink")?;
        sink.set_volume(self.volume);
        sink.append(source);

        if playing {
            sink.play();
        } else {
            sink.pause();
        }

        Ok(sink)
    }

    fn sync_position_from_sink(&mut self) {
        let Some(sink) = &self.sink else {
            return;
        };

        self.position = self.segment_start_position + sink.get_pos().as_secs_f32();

        if self.duration <= 0.0 {
            self.duration = self.position;
        } else if self.playing && self.position > self.duration && !sink.empty() {
            // Метаданные часто короче реального файла — расширяем duration по факту.
            self.duration = self.position;
        }
    }
}
