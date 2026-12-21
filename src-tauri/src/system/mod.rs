//! # System-Modul
//!
//! Kapselt alles rund um die Erkennung und Analyse der Laufzeitumgebung:
//! Container-Engine, Distribution, SELinux-Status, `PATH` für Engine-Aufrufe.
//!
//! Bis auf [`open`] (startet Browser/Dateimanager) ist dieses Modul rein
//! lesend – es verändert den Systemzustand nicht.

pub mod inspector;
pub mod open;
pub mod path;
pub mod process;
