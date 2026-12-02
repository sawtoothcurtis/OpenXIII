//! Own sounds for maps made with XIIIEd, playing in the original XIII and in OpenXIII.
//!
//! Each level of XIII loads the sound bank named after its title (LevelInfo.Title),
//! `Sounds\PC\<Title>.hxc` (UHXAUDIOSubsystem::LoadMapSounds), next to the
//! shared Fix bank. A Sound picked in XIIIEd is an object of a `.uax` package that holds only the
//! identifier (CUUID) of a resource of that bank. This crate copies a level bank of the game,
//! adds the map maker's sounds to it ([`hxc`]) and writes the package of Sounds pointing to them
//! ([`uax`]); [`kit`] reads the map maker's folder and settings.

pub mod hxc;
pub mod kit;
pub mod uax;
