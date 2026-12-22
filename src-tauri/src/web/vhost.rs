//! # vHost-Generator
//!
//! Erzeugt Nginx-Server-Konfigurationen pro Projekt. Für PHP-Projekte wird
//! an den passenden PHP-FPM-Container weitergeleitet; statische Projekte
//! werden direkt ausgeliefert.
//!
//! Die Projekt-Dateien liegen im Container unter `/var/www/<name>` (das
//! Host-Projektverzeichnis wird dorthin gemountet).

use super::catalog::PROXY_CERTS_DIR;
use super::php_env::php_container_name;
use crate::ssl::{cert_file_name, key_file_name};

/// Listen-Direktiven: immer HTTP (Port 80), bei vorhandenem Zertifikat
/// zusätzlich HTTPS (Port 443) mit dem Zertifikat des Projekts. HTTP
/// bleibt erreichbar (kein Redirect).
///
/// # Arguments
/// * `name` - Projektname (validiert; bestimmt die Zertifikatsdateien).
/// * `ssl`  - Zertifikat + Schlüssel existieren.
fn listen_block(name: &str, ssl: bool) -> String {
    let mut out = String::from("    listen 80;\n");
    if ssl {
        out.push_str(&format!(
            "    listen 443 ssl;\n    \
             ssl_certificate {PROXY_CERTS_DIR}/{};\n    \
             ssl_certificate_key {PROXY_CERTS_DIR}/{};\n",
            cert_file_name(name),
            key_file_name(name)
        ));
    }
    out
}

/// Template für PHP-Projekte. Platzhalter werden per `replace` ersetzt,
/// da die Nginx-Syntax geschweifte Klammern nutzt (kein Rust-`format!`).
const TPL_PHP: &str = r#"server {
__LISTEN__    server_name __DOMAIN__;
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
__LISTEN__    server_name __DOMAIN__;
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
/// * `php_version`  - PHP-Version (nur bei PHP-Projekten).
/// * `ssl`          - Zertifikat vorhanden → zusätzlich `listen 443 ssl`.
///
/// # Returns
/// Der fertige Config-Text.
pub fn generate(
    name: &str,
    domain: &str,
    project_type: &str,
    php_version: Option<&str>,
    ssl: bool,
) -> String {
    let listen = listen_block(name, ssl);
    if let Some(version) = php_version.filter(|_| project_type == "php") {
        let php = php_container_name(version, name);
        TPL_PHP
            .replace("__LISTEN__", &listen)
            .replace("__DOMAIN__", domain)
            .replace("__NAME__", name)
            .replace("__PHP__", &php)
    } else {
        TPL_STATIC
            .replace("__LISTEN__", &listen)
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
__LISTEN__    server_name __DOMAIN__;
    default_type text/plain;
    return 503 "Taurigon: PHP-FPM __VERSION__ ist nicht gestartet.\n";
}
"#;

/// Generiert die Platzhalter-Config für ein PHP-Projekt, dessen PHP-FPM
/// nicht läuft.
///
/// # Arguments
/// * `name`        - Projektname (validiert; für die Zertifikatsdateien).
/// * `domain`      - Server-Name, z. B. "myapp.localhost".
/// * `php_version` - z. B. "8.6" (bereits validiert).
/// * `ssl`         - Zertifikat vorhanden → zusätzlich `listen 443 ssl`.
pub fn generate_php_unavailable(name: &str, domain: &str, php_version: &str, ssl: bool) -> String {
    TPL_PHP_UNAVAILABLE
        .replace("__LISTEN__", &listen_block(name, ssl))
        .replace("__DOMAIN__", domain)
        .replace("__VERSION__", php_version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn php_config_forwards_to_the_php_container() {
        let c = generate("shop", "shop.localhost", "php", Some("8.6"), false);
        assert!(c.contains("fastcgi_pass taurigon-php86-shop:9000;"), "{c}");
    }

    #[test]
    fn without_ssl_only_http_is_served() {
        for c in [
            generate("shop", "shop.localhost", "php", Some("8.6"), false),
            generate("site", "site.localhost", "static", None, false),
            generate_php_unavailable("shop", "shop.localhost", "8.6", false),
        ] {
            assert!(c.contains("    listen 80;\n"), "{c}");
            assert!(!c.contains("443"), "{c}");
            assert!(!c.contains("ssl"), "{c}");
            assert!(!c.contains("__"), "{c}");
        }
    }

    #[test]
    fn with_ssl_https_is_added_and_http_stays() {
        let cases = [
            (
                "shop",
                generate("shop", "shop.localhost", "php", Some("8.6"), true),
            ),
            (
                "site",
                generate("site", "site.localhost", "static", None, true),
            ),
            (
                "shop",
                generate_php_unavailable("shop", "shop.localhost", "8.6", true),
            ),
        ];
        for (name, c) in cases {
            assert!(c.contains("    listen 80;\n"), "{c}");
            assert!(c.contains("    listen 443 ssl;\n"), "{c}");
            assert!(
                c.contains(&format!(
                    "    ssl_certificate /etc/nginx/certs/{name}.crt.pem;\n"
                )),
                "{c}"
            );
            assert!(
                c.contains(&format!(
                    "    ssl_certificate_key /etc/nginx/certs/{name}.key.pem;\n"
                )),
                "{c}"
            );
            // Kein Redirect auf HTTPS.
            assert!(!c.contains("return 301"), "{c}");
            assert!(!c.contains("__"), "{c}");
        }
    }

    #[test]
    fn unavailable_config_has_no_upstream() {
        let c = generate_php_unavailable("shop", "shop.localhost", "8.6", false);
        assert!(c.contains("server_name shop.localhost;"), "{c}");
        assert!(c.contains("PHP-FPM 8.6 ist nicht gestartet"), "{c}");
        // Ohne fastcgi_pass startet Nginx auch ohne PHP-Container.
        assert!(!c.contains("fastcgi_pass"), "{c}");
        assert!(c.contains("return 503"), "{c}");
    }

    #[test]
    fn ssl_block_sits_inside_the_server_block_and_uses_the_project_name() {
        // Die Zertifikatsdateien hängen nur vom Projektnamen ab (nicht von
        // der Domain) – geprüft mit einem Namen mit Bindestrich.
        for c in [
            generate("my-shop", "my-shop.localhost", "php", Some("8.6"), true),
            generate("my-shop", "my-shop.localhost", "static", None, true),
            generate_php_unavailable("my-shop", "my-shop.localhost", "8.4", true),
        ] {
            assert!(
                c.starts_with("server {\n    listen 80;\n    listen 443 ssl;\n"),
                "{c}"
            );
            let server_name = c
                .find("    server_name my-shop.localhost;")
                .expect("server_name");
            let key = c.find("ssl_certificate_key").expect("ssl_certificate_key");
            assert!(key < server_name, "{c}");
            assert_eq!(c.matches("listen 443 ssl;").count(), 1, "{c}");
            assert_eq!(c.matches("listen 80;").count(), 1, "{c}");
            assert_eq!(c.matches("ssl_certificate ").count(), 1, "{c}");
            assert!(c.contains("/etc/nginx/certs/my-shop.crt.pem;"), "{c}");
            assert!(c.contains("/etc/nginx/certs/my-shop.key.pem;"), "{c}");
            // Domain landet nicht im Zertifikatspfad.
            assert!(!c.contains("certs/my-shop.localhost"), "{c}");
            assert_eq!(c.matches('{').count(), c.matches('}').count(), "{c}");
        }
    }
}
