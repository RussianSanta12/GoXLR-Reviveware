//! GoXLR Autotune: records a short voice sample, measures your voice and background noise,
//! and suggests mic settings (noise gate, compressor, EQ, de-esser) for a GoXLR or GoXLR Mini.

pub mod analysis;
pub mod apply;
pub mod audio;
pub mod config;
pub mod suggest;

/// Sentences read aloud during calibration. They mix soft and loud sounds, plosives (p, b)
/// and sibilants (s, sh) so the measurements cover the whole voice.
pub const READING_SCRIPT: [&str; 6] = [
    "Hello, this is my normal speaking voice, at the volume I usually stream at.",
    "She sells sea shells by the sea shore, and the shells she sells are surely seashells.",
    "Peter picked a peck of pickled peppers; big bold bubbles burst by the boat.",
    "Sometimes I get excited and talk a bit louder, like this!",
    "And sometimes I lean back and speak quietly, almost a whisper.",
    "Thank you for listening. That's the end of the calibration.",
];
