//! The bounded lock-free queue the audio thread uses, kept in `deckard-plugins` (each
//! plug-in instance queues its events in one too).

pub use deckard_plugins::queue::Queue;
