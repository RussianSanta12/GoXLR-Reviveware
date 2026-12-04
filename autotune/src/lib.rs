//! GoXLR Autotune: records a short voice sample, measures your voice, background noise and
//! keyboard, and suggests mic settings (noise gate, compressor, EQ, de-esser) for a GoXLR or
//! GoXLR Mini. Suggestions can be saved as a new mic profile for the official app.

pub mod analysis;
pub mod apply;
pub mod audio;
pub mod compare;
pub mod config;
pub mod profile;
pub mod suggest;

/// Read aloud during calibration. Plain, natural sentences (no tongue twisters) that still
/// cover soft and loud speech, "s"/"sh" sounds and "p"/"b" sounds, like normal talking does.
pub const READING_SCRIPT: [&str; 6] = [
    "Hi everyone, welcome back. Today I want to talk you through what I've been working on this week.",
    "I spent most of Saturday sorting out my desk, tidying the cables, and getting my microphone set up properly.",
    "When something exciting happens in a game, I usually get a bit louder, so let's try that now: that was brilliant!",
    "Other times I lean back and speak more quietly, like when I'm reading the chat or thinking about what to say next.",
    "If you have any questions about the setup, just put them in the chat and I'll answer them at the end.",
    "Thanks for spending some time with me today. Take care, and I'll see you next time.",
];
