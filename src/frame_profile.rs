use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static ENABLED: AtomicBool = AtomicBool::new(false);
static FRAME_COUNT: AtomicU64 = AtomicU64::new(0);
static REPORT_ANCHOR: Mutex<Option<(Instant, u64)>> = Mutex::new(None);

const REPORT_EVERY: u64 = 120;

/// Включить через `QMOK_PROFILE=1`.
pub fn init_from_env() {
    if std::env::var("QMOK_PROFILE").as_deref() == Ok("1") {
        ENABLED.store(true, Ordering::Relaxed);
        eprintln!("qmok: frame profiling enabled (QMOK_PROFILE=1)");
    }
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub struct FrameProfiler {
    frame_start: Instant,
    phases: HashMap<&'static str, Duration>,
}

impl FrameProfiler {
    pub fn begin() -> Self {
        Self {
            frame_start: Instant::now(),
            phases: HashMap::new(),
        }
    }

    pub fn phase(&mut self, label: &'static str, elapsed: Duration) {
        if enabled() {
            *self.phases.entry(label).or_insert(Duration::ZERO) += elapsed;
        }
    }

    pub fn finish(mut self) {
        if !enabled() {
            return;
        }

        let total = self.frame_start.elapsed();
        self.phases.insert("total", total);

        let n = FRAME_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
        if !n.is_multiple_of(REPORT_EVERY) {
            return;
        }

        let mut anchor = REPORT_ANCHOR.lock().expect("profile anchor");
        let avg_fps = anchor.map(|(start, start_n)| {
            let frames = n - start_n;
            frames as f64 / start.elapsed().as_secs_f64()
        });
        *anchor = Some((Instant::now(), n));

        let mut lines: Vec<_> = self.phases.iter().collect();
        lines.sort_by(|a, b| b.1.cmp(a.1));

        eprintln!("--- qmok frame profile (frame #{n}) ---");
        if let Some(fps) = avg_fps {
            eprintln!("  avg {REPORT_EVERY} frames: {fps:.1} fps");
        }
        for (label, dur) in lines {
            let ms = dur.as_secs_f64() * 1000.0;
            let pct = if total.is_zero() {
                0.0
            } else {
                dur.as_secs_f64() / total.as_secs_f64() * 100.0
            };
            eprintln!("  {label:16} {ms:6.2} ms  ({pct:5.1}%)");
        }
        eprintln!("---");
    }
}

pub struct PhaseGuard<'a> {
    profiler: &'a mut FrameProfiler,
    label: &'static str,
    start: Instant,
}

impl<'a> PhaseGuard<'a> {
    pub fn new(profiler: &'a mut FrameProfiler, label: &'static str) -> Self {
        Self {
            profiler,
            label,
            start: Instant::now(),
        }
    }
}

impl Drop for PhaseGuard<'_> {
    fn drop(&mut self) {
        self.profiler.phase(self.label, self.start.elapsed());
    }
}
