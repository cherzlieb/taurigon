//! # System-Modul
//!
//! Kapselt alles rund um die Erkennung und Analyse der Laufzeitumgebung:
//! Container-Engine, Distribution, SELinux-Status, `PATH` für Engine-Aufrufe.
//!
//! Dieses Modul ist rein lesend – es verändert den Systemzustand nicht.

pub mod inspector;
pub mod path;
