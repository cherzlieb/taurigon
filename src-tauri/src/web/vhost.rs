//! # vHost-Generator
//!
//! Erzeugt Nginx-Server-Konfigurationen pro Projekt. Für PHP-Projekte wird
//! an den passenden PHP-FPM-Container weitergeleitet; statische Projekte
//! werden direkt ausgeliefert.
//!
//! Die Projekt-Dateien liegen im Container unter `/var/www/<name>` (das
//! Host-Projektverzeichnis wird dorthin gemountet).

use super::catalog::php_container_name;

/// Template für PHP-Projekte. Platzhalter werden per `replace` ersetzt,
/// da die Nginx-Syntax geschweifte Klammern nutzt (kein Rust-`format!`).
const TPL_PHP: &str = r#"server {
    listen 80;
    server_name __DOMAIN__;
    root /var/www/__NAME__;
    index index.php index.html;

    location / {
        try_files $uri $uri/ /index.php?$query_string;
    }

    location ~ \.php$ {
        fastcgi_pass __PHP__:9000;
        fastcgi_index index.php;
        include fastcgi_params;
        fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;
    }
}
"#;

/// Template für statische Projekte.
const TPL_STATIC: &str = r#"server {
    listen 80;
    server_name __DOMAIN__;
    root /var/www/__NAME__;
    index index.html;

    location / {
        try_files $uri $uri/ =404;
    }
}
"#;

/// Generiert die Nginx-Config für ein Projekt.
///
/// # Arguments
/// * `name`         - Projektname (= Verzeichnis unter /var/www).
/// * `domain`       - Server-Name, z. B. "myapp.localhost".
/// * `project_type` - "php" oder "static".
/// * `php_version`  - z. B. Some("8.3") bei PHP-Projekten.
///
/// # Returns
/// Der fertige Config-Text.
pub fn generate(name: &str, domain: &str, project_type: &str, php_version: Option<&str>) -> String {
    if project_type == "php" {
        let version = php_version.unwrap_or("8.3");
        let php = php_container_name(version);
        TPL_PHP
            .replace("__DOMAIN__", domain)
            .replace("__NAME__", name)
            .replace("__PHP__", &php)
    } else {
        TPL_STATIC
            .replace("__DOMAIN__", domain)
            .replace("__NAME__", name)
    }
}

/// Template für PHP-Projekte, deren PHP-FPM-Container nicht läuft.
///
/// Nginx löst `fastcgi_pass <container>` beim Start/Reload auf und startet
/// nicht, wenn der Container fehlt. Statt der normalen Config bekommt das
/// Projekt dann eine verständliche 503-Antwort.
const TPL_PHP_UNAVAILABLE: &str = r#"server {
    listen 80;
    server_name __DOMAIN__;
    default_type text/plain;
    return 503 "Taurigon: PHP-FPM __VERSION__ ist nicht gestartet.\n";
}
"#;

/// Generiert die Platzhalter-Config für ein PHP-Projekt, dessen PHP-FPM
/// nicht läuft.
///
/// # Arguments
/// * `domain`      - Server-Name, z. B. "myapp.localhost".
/// * `php_version` - z. B. "8.6" (bereits validiert).
pub fn generate_php_unavailable(domain: &str, php_version: &str) -> String {
    TPL_PHP_UNAVAILABLE
        .replace("__DOMAIN__", domain)
        .replace("__VERSION__", php_version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn php_config_forwards_to_the_php_container() {
        let c = generate("shop", "shop.localhost", "php", Some("8.3"));
        assert!(c.contains("fastcgi_pass taurigon-php83:9000;"), "{c}");
    }

    #[test]
    fn unavailable_config_has_no_upstream() {
        let c = generate_php_unavailable("shop.localhost", "8.6");
        assert!(c.contains("server_name shop.localhost;"), "{c}");
        assert!(c.contains("PHP-FPM 8.6 ist nicht gestartet"), "{c}");
        // Ohne fastcgi_pass startet Nginx auch ohne PHP-Container.
        assert!(!c.contains("fastcgi_pass"), "{c}");
        assert!(c.contains("return 503"), "{c}");
    }
}
