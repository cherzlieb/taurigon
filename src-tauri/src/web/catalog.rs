//! # Web-Katalog
//!
//! Definitionen für die Web-Infrastruktur: Nginx-Reverse-Proxy und die
//! PHP-FPM-Container (pro Version, geteilt über alle Projekte).

/// Container-Name des Nginx-Reverse-Proxys.
pub const PROXY_NAME: &str = "taurigon-proxy";

/// Image des Reverse-Proxys.
pub const PROXY_IMAGE: &str = "docker.io/library/nginx:alpine";

/// Standard-Host-Port des Proxys (HTTP). Der tatsächlich genutzte Port kann
/// vom Nutzer geändert werden, siehe [`crate::ports::EffectivePorts`].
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
    fn web_components_ids_names_and_containers() {
        let all = WebComponent::all();
        let ids: Vec<_> = all.iter().map(|c| c.id()).collect();
        assert_eq!(ids, ["proxy", "php82", "php83", "php84"]);
        assert_eq!(all[0].display_name(), "Nginx-Proxy");
        assert_eq!(all[2].display_name(), "PHP-FPM 8.3");
        assert_eq!(all[0].container_name(), PROXY_NAME);
        assert_eq!(all[2].container_name(), "taurigon-php83");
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
    fn php_container_name_and_image() {
        assert_eq!(php_container_name("8.3"), "taurigon-php83");
        assert_eq!(php_image("8.3"), "docker.io/library/php:8.3-fpm-alpine");
    }
}
