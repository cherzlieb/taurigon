//! # Web-Katalog
//!
//! Definitionen für die Web-Infrastruktur: Nginx-Reverse-Proxy und die
//! PHP-FPM-Container (pro Version, geteilt über alle Projekte).

/// Container-Name des Nginx-Reverse-Proxys.
pub const PROXY_NAME: &str = "taurigon-proxy";

/// Image des Reverse-Proxys.
pub const PROXY_IMAGE: &str = "docker.io/library/nginx:alpine";

/// Host-Port, auf dem der Proxy lauscht (HTTP).
pub const PROXY_HTTP_PORT: u16 = 8080;

/// Unterstützte PHP-Versionen (für PHP-FPM-Container).
pub const PHP_VERSIONS: [&str; 3] = ["8.2", "8.3", "8.4"];

/// Prüft, ob eine PHP-Version in [`PHP_VERSIONS`] enthalten ist.
pub fn is_supported_php_version(version: &str) -> bool {
    PHP_VERSIONS.contains(&version)
}

/// Liefert den Container-Namen für eine PHP-Version.
///
/// # Beispiel
/// `"8.3"` → `"taurigon-php83"`
pub fn php_container_name(version: &str) -> String {
    format!("taurigon-php{}", version.replace('.', ""))
}

/// Liefert das PHP-FPM-Image für eine Version.
///
/// # Beispiel
/// `"8.3"` → `"docker.io/library/php:8.3-fpm-alpine"`
pub fn php_image(version: &str) -> String {
    format!("docker.io/library/php:{version}-fpm-alpine")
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
    }

    #[test]
    fn unsupported_versions_are_rejected() {
        let cases = [
            "",
            "7.4",
            "8.1",
            "8.5",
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
    fn php_container_name_and_image() {
        assert_eq!(php_container_name("8.3"), "taurigon-php83");
        assert_eq!(php_image("8.3"), "docker.io/library/php:8.3-fpm-alpine");
    }
}
