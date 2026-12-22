//! # Web-Katalog
//!
//! Definitionen für die Web-Infrastruktur: Nginx-Reverse-Proxy und die
//! PHP-FPM-Container (pro Version, geteilt über alle Projekte).

use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// Container-Name des Nginx-Reverse-Proxys.
pub const PROXY_NAME: &str = "taurigon-proxy";

/// Image des Reverse-Proxys.
pub const PROXY_IMAGE: &str = "docker.io/library/nginx:alpine";

/// Standard-Host-Port des Proxys (HTTP). Der tatsächlich genutzte Port kann
/// vom Nutzer geändert werden, siehe [`crate::ports::EffectivePorts`].
pub const PROXY_HTTP_PORT: u16 = 8080;

/// Standard-Host-Port des Proxys für HTTPS (Container-Port 443). Anpassbar
/// wie [`PROXY_HTTP_PORT`] (Schlüssel `proxy_https`).
pub const PROXY_HTTPS_PORT: u16 = 8443;

/// Zielverzeichnis der Projekt-Zertifikate im Proxy-Container (read-only).
pub const PROXY_CERTS_DIR: &str = "/etc/nginx/certs";

/// Host-Ports des Proxys (HTTP und HTTPS), jeweils effektiv (Override oder
/// Standard, siehe [`crate::ports::EffectivePorts::proxy_ports`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProxyPorts {
    /// Host-Port für Container-Port 80.
    pub http: u16,
    /// Host-Port für Container-Port 443.
    pub https: u16,
}

/// Eine unterstützte PHP-Version mit Ende des Security-Supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhpVersionInfo {
    /// Version im Format "8.x" (nur Ziffern und Punkt).
    pub version: &'static str,
    /// Ende des Security-Supports als ISO-Datum (`YYYY-MM-DD`).
    pub eol_date: &'static str,
}

/// Einzige Quelle der unterstützten PHP-Versionen, aufsteigend sortiert.
///
/// Neue Version: hier eintragen – Allowlist, Web-Komponenten und
/// [`php_versions`] leiten sich daraus ab.
pub const PHP_VERSION_INFOS: [PhpVersionInfo; 5] = [
    PhpVersionInfo {
        version: "8.2",
        eol_date: "2026-12-31",
    },
    PhpVersionInfo {
        version: "8.3",
        eol_date: "2027-12-31",
    },
    PhpVersionInfo {
        version: "8.4",
        eol_date: "2028-12-31",
    },
    PhpVersionInfo {
        version: "8.5",
        eol_date: "2029-12-31",
    },
    PhpVersionInfo {
        version: "8.6",
        eol_date: "2030-12-31",
    },
];

/// Unterstützte PHP-Versionen (für PHP-FPM-Container), aufsteigend.
/// Abgeleitet aus [`PHP_VERSION_INFOS`].
pub const PHP_VERSIONS: [&str; PHP_VERSION_INFOS.len()] = {
    let mut out = [""; PHP_VERSION_INFOS.len()];
    let mut i = 0;
    while i < out.len() {
        out[i] = PHP_VERSION_INFOS[i].version;
        i += 1;
    }
    out
};

/// Standard-PHP-Version für neue Projekte.
pub const DEFAULT_PHP_VERSION: &str = "8.6";

/// Vorlaufzeit in Tagen: Endet der Security-Support innerhalb dieser Frist
/// (oder ist er schon vorbei), gilt die Version als veraltet.
pub const PHP_DEPRECATION_LEAD_DAYS: i64 = 90;

/// Prüft, ob eine PHP-Version in [`PHP_VERSIONS`] enthalten ist.
pub fn is_supported_php_version(version: &str) -> bool {
    PHP_VERSIONS.contains(&version)
}

/// PHP-Version fürs Frontend (Auswahl beim Anlegen von Projekten).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PhpVersionDto {
    /// Version, z. B. "8.5".
    pub version: String,
    /// `true` genau bei [`DEFAULT_PHP_VERSION`].
    pub is_default: bool,
    /// Security-Support endet in weniger als
    /// [`PHP_DEPRECATION_LEAD_DAYS`] Tagen oder ist bereits vorbei.
    pub deprecated: bool,
    /// Ende des Security-Supports als ISO-Datum (`YYYY-MM-DD`).
    pub eol_date: String,
}

/// Liefert alle PHP-Versionen, neueste zuerst, bewertet gegen `today_days`
/// (Tage seit 1970-01-01, UTC).
pub fn php_versions(today_days: i64) -> Vec<PhpVersionDto> {
    PHP_VERSION_INFOS
        .iter()
        .rev()
        .map(|info| PhpVersionDto {
            version: info.version.to_string(),
            is_default: info.version == DEFAULT_PHP_VERSION,
            deprecated: is_php_deprecated(info.eol_date, today_days),
            eol_date: info.eol_date.to_string(),
        })
        .collect()
}

/// Wie [`php_versions`], bewertet gegen das heutige Datum.
pub fn php_versions_today() -> Vec<PhpVersionDto> {
    php_versions(today_days())
}

/// Prüft, ob eine Version mit Support-Ende `eol_date` (ISO) zum Tag
/// `today_days` (Tage seit 1970-01-01) als veraltet gilt: Support-Ende liegt
/// vor `heute + PHP_DEPRECATION_LEAD_DAYS`.
pub fn is_php_deprecated(eol_date: &str, today_days: i64) -> bool {
    // ISO-Daten mit vierstelligem Jahr sind lexikografisch vergleichbar.
    eol_date < iso_date_from_days(today_days + PHP_DEPRECATION_LEAD_DAYS).as_str()
}

/// Heutiges Datum (UTC) als Tage seit 1970-01-01.
fn today_days() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| (d.as_secs() / 86_400) as i64)
        .unwrap_or(0)
}

/// Wandelt Tage seit 1970-01-01 in ein ISO-Datum (`YYYY-MM-DD`).
fn iso_date_from_days(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Tage seit 1970-01-01 → (Jahr, Monat, Tag) im proleptischen
/// Gregorianischen Kalender.
///
/// Algorithmus `civil_from_days` von Howard Hinnant
/// (<https://howardhinnant.github.io/date_algorithms.html>).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11], März = 0
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32; // [1, 12]
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Liefert den Container-Namen für eine PHP-Version.
///
/// # Beispiel
/// `"8.3"` → `"taurigon-php83"`
pub fn php_container_name(version: &str) -> String {
    format!("taurigon-php{}", version.replace('.', ""))
}

/// Bauanleitung des lokalen PHP-Images (Erweiterungen + Composer).
pub const PHP_CONTAINERFILE: &str = include_str!("php.Containerfile");

/// Liefert den Namen des lokal gebauten PHP-FPM-Images für eine Version.
///
/// Der Tag enthält eine Prüfsumme von [`PHP_CONTAINERFILE`]: Ändert sich die
/// Bauanleitung, wird neu gebaut und der Container ersetzt.
///
/// # Beispiel
/// `"8.3"` → `"localhost/taurigon-php:8.3-1a2b3c4d"`
pub fn php_image(version: &str) -> String {
    format!(
        "localhost/taurigon-php:{version}-{:08x}",
        fnv1a(PHP_CONTAINERFILE.as_bytes())
    )
}

/// FNV-1a (32 Bit): stabile Kennung, nicht für Sicherheitszwecke.
fn fnv1a(data: &[u8]) -> u32 {
    data.iter().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    })
}

/// Ein einzeln verwaltbarer Container der Web-Infrastruktur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebComponent {
    /// Der Nginx-Reverse-Proxy.
    Proxy,
    /// Ein PHP-FPM-Container (Version aus [`PHP_VERSIONS`]).
    Php(&'static str),
}

impl WebComponent {
    /// Alle Komponenten: Proxy, danach PHP-FPM in der Reihenfolge von
    /// [`PHP_VERSIONS`].
    pub fn all() -> Vec<WebComponent> {
        std::iter::once(WebComponent::Proxy)
            .chain(PHP_VERSIONS.into_iter().map(WebComponent::Php))
            .collect()
    }

    /// Stabile Kennung fürs Frontend (z. B. "proxy", "php83").
    pub fn id(&self) -> String {
        match self {
            WebComponent::Proxy => "proxy".to_string(),
            WebComponent::Php(v) => format!("php{}", v.replace('.', "")),
        }
    }

    /// Parst eine Kennung; `None` bei unbekannter Kennung.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::all().into_iter().find(|c| c.id() == id)
    }

    /// Anzeigename (z. B. "Nginx-Proxy", "PHP-FPM 8.3").
    pub fn display_name(&self) -> String {
        match self {
            WebComponent::Proxy => "Nginx-Proxy".to_string(),
            WebComponent::Php(v) => format!("PHP-FPM {v}"),
        }
    }

    /// Container-Name der Komponente.
    pub fn container_name(&self) -> String {
        match self {
            WebComponent::Proxy => PROXY_NAME.to_string(),
            WebComponent::Php(v) => php_container_name(v),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_versions_are_accepted() {
        for v in PHP_VERSIONS {
            assert!(is_supported_php_version(v), "{v:?}");
        }
        assert!(is_supported_php_version("8.2"));
        assert!(is_supported_php_version("8.3"));
        assert!(is_supported_php_version("8.4"));
        assert!(is_supported_php_version("8.5"));
        assert!(is_supported_php_version("8.6"));
    }

    #[test]
    fn php_versions_derive_from_single_table() {
        assert_eq!(PHP_VERSIONS, ["8.2", "8.3", "8.4", "8.5", "8.6"]);
        for (v, info) in PHP_VERSIONS.iter().zip(PHP_VERSION_INFOS) {
            assert_eq!(*v, info.version);
            // ISO-Format YYYY-MM-DD (Voraussetzung für den String-Vergleich).
            let b = info.eol_date.as_bytes();
            assert_eq!(b.len(), 10, "{:?}", info.eol_date);
            assert_eq!((b[4], b[7]), (b'-', b'-'), "{:?}", info.eol_date);
        }
        // Aufsteigend sortiert, Support-Enden ebenfalls aufsteigend.
        for pair in PHP_VERSION_INFOS.windows(2) {
            assert!(pair[0].eol_date < pair[1].eol_date);
        }
    }

    #[test]
    fn default_php_version_is_supported_and_unique() {
        assert!(is_supported_php_version(DEFAULT_PHP_VERSION));
        let list = php_versions(0);
        let defaults: Vec<_> = list.iter().filter(|v| v.is_default).collect();
        assert_eq!(defaults.len(), 1);
        assert_eq!(defaults[0].version, DEFAULT_PHP_VERSION);
    }

    #[test]
    fn php_versions_dto_newest_first() {
        let list = php_versions(days(2026, 12, 21));
        let versions: Vec<_> = list.iter().map(|v| v.version.as_str()).collect();
        assert_eq!(versions, ["8.6", "8.5", "8.4", "8.3", "8.2"]);
        assert_eq!(list[4].eol_date, "2026-12-31");
        assert_eq!(list[0].eol_date, "2030-12-31");
        let deprecated: Vec<_> = list.iter().map(|v| v.deprecated).collect();
        assert_eq!(deprecated, [false, false, false, false, true]);
    }

    #[test]
    fn php_versions_dto_serializes_snake_case() {
        let json = serde_json::to_value(&php_versions(0)[0]).unwrap();
        let mut keys: Vec<_> = json.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["deprecated", "eol_date", "is_default", "version"]);
    }

    #[test]
    fn deprecation_uses_90_day_lead_time() {
        let today = days(2026, 12, 21);
        assert!(is_php_deprecated("2026-12-31", today)); // 8.2
        assert!(!is_php_deprecated("2027-12-31", today)); // 8.3

        let later = days(2027, 10, 15);
        assert!(is_php_deprecated("2027-12-31", later)); // 8.3
        assert!(!is_php_deprecated("2028-12-31", later)); // 8.4

        // Bereits abgelaufen.
        assert!(is_php_deprecated("2026-12-31", days(2027, 6, 1)));

        // Grenze: Support-Ende genau heute + 90 Tage → noch nicht veraltet,
        // einen Tag früher → veraltet.
        let edge = days(2029, 12, 31) - PHP_DEPRECATION_LEAD_DAYS;
        assert!(!is_php_deprecated("2029-12-31", edge));
        assert!(is_php_deprecated("2029-12-31", edge + 1));
    }

    /// Umkehrung von `civil_from_days` (Hinnant `days_from_civil`), nur für Tests.
    fn days(y: i64, m: i64, d: i64) -> i64 {
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let mp = if m > 2 { m - 3 } else { m + 9 };
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    #[test]
    fn civil_from_days_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(20_808), (2026, 12, 21));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(iso_date_from_days(20_808), "2026-12-21");
        assert_eq!(iso_date_from_days(11_016), "2000-02-29");

        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2000, 2, 29), 11_016);
        assert_eq!(days(2026, 12, 21), 20_808);
    }

    #[test]
    fn civil_from_days_round_trips() {
        // 1900-01-01 bis ca. 2100 inkl. Schaltjahr-Sonderfälle 1900/2000/2100.
        for n in -25_567..47_500 {
            let (y, m, d) = civil_from_days(n);
            assert_eq!(days(y, i64::from(m), i64::from(d)), n, "{n}");
        }
        assert_eq!(civil_from_days(days(1900, 3, 1) - 1), (1900, 2, 28));
        assert_eq!(civil_from_days(days(2100, 3, 1) - 1), (2100, 2, 28));
    }

    #[test]
    fn today_is_plausible() {
        // Laufzeit-Datum liegt nach dem Erstellen dieses Codes.
        assert!(today_days() >= days(2026, 1, 1));
        assert_eq!(php_versions_today().len(), PHP_VERSIONS.len());
    }

    #[test]
    fn unsupported_versions_are_rejected() {
        let cases = [
            "",
            "7.4",
            "8.1",
            "8.7",
            "9.0",
            "8",
            "8.3.0",
            "83",
            " 8.3",
            "8.3 ",
            "8.3\n",
            "8.3-fpm",
            "../8.3",
            "8.3/..",
            "latest",
            "\u{FF18}.3",
        ];
        for v in cases {
            assert!(!is_supported_php_version(v), "{v:?}");
        }
    }

    #[test]
    fn php_versions_are_safe_for_names_and_paths() {
        // Versionen landen in Container-/Image-Namen: nur Ziffern und Punkte.
        for v in PHP_VERSIONS {
            assert!(v.chars().all(|c| c.is_ascii_digit() || c == '.'), "{v:?}");
        }
    }

    #[test]
    fn web_components_ids_names_and_containers() {
        let all = WebComponent::all();
        let ids: Vec<_> = all.iter().map(|c| c.id()).collect();
        assert_eq!(ids, ["proxy", "php82", "php83", "php84", "php85", "php86"]);
        assert_eq!(all[0].display_name(), "Nginx-Proxy");
        assert_eq!(all[2].display_name(), "PHP-FPM 8.3");
        assert_eq!(all[4].display_name(), "PHP-FPM 8.5");
        assert_eq!(all[5].display_name(), "PHP-FPM 8.6");
        assert_eq!(all[0].container_name(), PROXY_NAME);
        assert_eq!(all[2].container_name(), "taurigon-php83");
        assert_eq!(all[4].container_name(), "taurigon-php85");
        assert_eq!(all[5].container_name(), "taurigon-php86");
        for c in &all {
            assert_eq!(WebComponent::from_id(&c.id()), Some(*c));
        }
    }

    #[test]
    fn unknown_web_component_ids_are_rejected() {
        for id in [
            "",
            "php",
            "php81",
            "php87",
            "php8.3",
            "8.3",
            "PROXY",
            "taurigon-proxy",
            "mariadb",
        ] {
            assert_eq!(WebComponent::from_id(id), None, "{id:?}");
        }
    }

    #[test]
    fn fnv1a_known_vectors() {
        assert_eq!(fnv1a(b""), 0x811c_9dc5);
        assert_eq!(fnv1a(b"a"), 0xe40c_292c);
    }

    #[test]
    fn php_container_name_and_image() {
        assert_eq!(php_container_name("8.3"), "taurigon-php83");
        assert!(php_image("8.3").starts_with("localhost/taurigon-php:8.3-"));
        assert_eq!(php_container_name("8.5"), "taurigon-php85");
        assert!(php_image("8.5").starts_with("localhost/taurigon-php:8.5-"));
        assert_eq!(php_container_name("8.6"), "taurigon-php86");
        assert!(php_image("8.6").starts_with("localhost/taurigon-php:8.6-"));
    }
}
