//! Network co-op in lockstep, improved build: the pace at which a large piece cut in chunks (a
//! screen or texture of the lobby, the settings and save of the meeting) is sent: how much goes
//! ahead of the acknowledgements, and when a chunk not acknowledged goes again. Both follow the
//! link measured, so that a slow one is not filled with chunks sent again for nothing.

/// Datagrams of a piece sent ahead of the acknowledgements, at most (an acknowledgement
/// names those received past the first one missing, in 64 bits).
const WINDOW: usize = 48;
/// Datagrams of a piece sent ahead at first, and at least once the link loses some.
const WINDOW_START: usize = 8;
const WINDOW_MIN: usize = 2;
/// A datagram of a piece not acknowledged is sent again after the round trip measured plus a
/// margin, within these bounds, and after the first one before any measure (seconds).
const RESEND_MIN: f64 = 0.1;
const RESEND_MAX: f64 = 3.0;
const RESEND_START: f64 = 1.0;
/// The margin, at least: both machines read and answer once a frame (seconds).
const RESEND_MARGIN: f64 = 0.05;

/// A chunk of a piece being sent.
#[derive(Clone, Copy, Default)]
struct Chunk {
    /// When it last left (None: not yet).
    sent: Option<f64>,
    /// Sent more than once: its acknowledgement says nothing of the round trip.
    again: bool,
    acked: bool,
}

/// The pace on a link: the link's round trip, and how much is sent ahead.
pub(crate) struct Pace {
    /// Smoothed round trip and its mean deviation (seconds), once measured.
    rtt: Option<(f64, f64)>,
    /// A chunk not acknowledged goes again after this (seconds): from the round trip, doubled each
    /// time nothing came in time, until a new measure.
    resend: f64,
    last_late: f64,
    window: usize,
}

impl Default for Pace {
    fn default() -> Pace {
        Pace { rtt: None, resend: RESEND_START, last_late: f64::NEG_INFINITY, window: WINDOW_START }
    }
}

impl Pace {
    /// A chunk sent once was acknowledged after `t` seconds (Jacobson's estimator, as TCP).
    fn measured(&mut self, t: f64) {
        let (mean, spread) = match self.rtt {
            Some((mean, spread)) => (mean + (t - mean) / 8.0, spread + ((t - mean).abs() - spread) / 4.0),
            None => (t, t / 2.0),
        };
        self.rtt = Some((mean, spread));
        self.resend = (mean + (4.0 * spread).max(RESEND_MARGIN)).clamp(RESEND_MIN, RESEND_MAX);
    }

    /// Chunks are late at `now`: the wait doubles and less is sent ahead, once for all those that
    /// left together.
    fn late(&mut self, now: f64) {
        if now - self.last_late >= self.resend {
            self.last_late = now;
            self.resend = (self.resend * 2.0).min(RESEND_MAX);
            self.window = (self.window / 2).max(WINDOW_MIN);
        }
    }
}

/// The chunks of a piece being sent.
#[derive(Default)]
pub(crate) struct PacedStream {
    chunks: Vec<Chunk>,
    /// The chunks before this one are all acknowledged.
    acked: usize,
}

impl PacedStream {
    /// A piece of `count` chunks (an empty one is one chunk).
    pub(crate) fn new(count: usize) -> PacedStream {
        PacedStream { chunks: vec![Chunk::default(); count.max(1)], acked: 0 }
    }

    /// Every chunk is acknowledged.
    pub(crate) fn done(&self) -> bool {
        self.acked >= self.chunks.len()
    }

    /// The other machine has the `contiguous` first chunks, and those of `past` (bit i: the chunk
    /// i after the first one missing).
    pub(crate) fn acknowledged(&mut self, contiguous: usize, past: u64, pace: &mut Pace, now: f64) {
        if contiguous > self.chunks.len() {
            return;
        }
        let beyond = (0..64).filter(|i| past >> i & 1 != 0).map(|i| contiguous + 1 + i);
        for i in (self.acked..contiguous).chain(beyond) {
            let Some(c) = self.chunks.get_mut(i).filter(|c| !c.acked) else { continue };
            let Some(sent) = c.sent else { continue };
            c.acked = true;
            pace.window = (pace.window + 1).min(WINDOW);
            if !c.again {
                pace.measured(now - sent);
            }
        }
        while self.chunks.get(self.acked).is_some_and(|c| c.acked) {
            self.acked += 1;
        }
    }

    /// The chunks to send at `now`: those never sent, and those whose acknowledgement is late.
    /// `fixed`: the negative controls' wait, whatever the link.
    pub(crate) fn take_due(&mut self, pace: &mut Pace, now: f64, fixed: Option<f64>) -> Vec<usize> {
        let wait = fixed.unwrap_or(pace.resend);
        let ahead = |window: usize| self.acked..(self.acked + window).min(self.chunks.len());
        let late = |c: &Chunk| !c.acked && c.sent.is_some_and(|t| now - t >= wait);
        if self.chunks[ahead(pace.window)].iter().any(late) {
            pace.late(now);
        }
        let due: Vec<usize> = ahead(pace.window).filter(|&i| self.chunks[i].sent.is_none() || late(&self.chunks[i])).collect();
        for &i in &due {
            let c = &mut self.chunks[i];
            *c = Chunk { sent: Some(now), again: c.sent.is_some(), acked: false };
        }
        due
    }
}

/// The receiving side: the chunks received past the first one missing (`contiguous`), for the
/// acknowledgement ([`PacedStream::acknowledged`]).
pub(crate) fn chunks_past(chunks: &[Option<Vec<u8>>], contiguous: usize) -> u64 {
    chunks.iter().skip(contiguous + 1).take(64).enumerate().fold(0, |m, (i, c)| m | u64::from(c.is_some()) << i)
}
