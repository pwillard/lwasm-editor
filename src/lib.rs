//! LWASM Editor: a Windows editor that runs the LWTOOLS `lwasm.exe`
//! assembler (6809 / 6309) and shows its results next to the source.
//!
//! - [`lwasm`] runs lwasm.exe on the editor text and reads its messages.
//! - [`listing`] parses the lwasm listing (addresses, bytes, cycles, symbols).
//! - [`reference`] is the instruction / directive / pragma help.
//! - [`lint`] checks labels and names before assembling.
//! - [`gui`] is the egui editor window.

pub mod gui;
pub mod lint;
pub mod listing;
pub mod lwasm;
pub mod reference;
pub mod text;
