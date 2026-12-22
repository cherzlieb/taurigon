//! # PHP-Umgebung je Projekt
//!
//! Jedes PHP-Projekt läuft in einem eigenen Container. Grundlage ist das
//! Basis-Image seiner PHP-Version ([`php_image`]); wählt das Projekt Tools
//! aus oder ergänzt eigene Zeilen, entsteht darauf ein Projekt-Image.

use serde::Serialize;

use super::catalog::{fnv1a, php_image};

/// Präfix der Projekt-Images.
pub const PROJECT_IMAGE_PREFIX: &str = "localhost/taurigon-project:";

/// Maximale Länge eines Container-Namens (zugleich DNS-Label im Netzwerk).
const MAX_CONTAINER_NAME: usize = 63;

/// Maximale Länge der eigenen Containerfile-Zeilen.
const MAX_EXTRA_LEN: usize = 4000;

/// Ein Tool, das sich je Projekt ankreuzen lässt.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct PhpTool {
    /// Stabile Kennung (in der DB gespeichert).
    pub id: &'static str,
    /// Anzeigename.
    pub label: &'static str,
    /// Kurze Erklärung.
    pub description: &'static str,
    /// Containerfile-Zeilen.
    #[serde(skip)]
    snippet: &'static str,
}

/// Verfügbare Tools (Reihenfolge = Reihenfolge im Containerfile).
pub const PHP_TOOLS: [PhpTool; 3] = [
    PhpTool {
        id: "node",
        label: "Node.js + npm",
        description: "Frontend-Builds, z. B. für Shopware oder Laravel",
        snippet: "RUN apk add --no-cache nodejs npm\n",
    },
    PhpTool {
        id: "wpcli",
        label: "WP-CLI",
        description: "WordPress auf der Kommandozeile (Befehl „wp“)",
        // Nur der Befehl „wp“ bekommt mehr Speicher (128 MB reichen z. B.
        // für „wp core download“ nicht), PHP-FPM bleibt unverändert.
        snippet: "RUN curl -fsSL -o /usr/local/lib/wp-cli.phar \
            https://github.com/wp-cli/wp-cli/releases/download/v3.0.1/wp-cli-3.0.1.phar \
            && echo \"9fa301a5a49818abc77f5a0c70656978487cefc53150c1abc3ac2562d733a161  /usr/local/lib/wp-cli.phar\" \
            | sha256sum -c - \
            && printf '#!/bin/sh\\nexec php -d memory_limit=512M /usr/local/lib/wp-cli.phar \"$@\"\\n' \
            > /usr/local/bin/wp && chmod 755 /usr/local/bin/wp\n",
    },
    PhpTool {
        id: "dbclients",
        label: "Datenbank-Clients",
        description: "mariadb, mariadb-dump, psql, pg_dump",
        snippet: "RUN apk add --no-cache mariadb-client postgresql-client\n",
    },
];

/// Container-Name eines Projekts, z. B. `taurigon-php86-shop1` (Name und
/// Version müssen validiert sein). Zu lange Namen werden gekürzt und mit einer
/// Prüfsumme eindeutig gehalten.
pub fn php_container_name(version: &str, project: &str) -> String {
    let full = format!("taurigon-php{}-{project}", version.replace('.', ""));
    if full.len() <= MAX_CONTAINER_NAME {
        return full;
    }
    let suffix = format!("-{:08x}", fnv1a(project.as_bytes()));
    format!("{}{suffix}", &full[..MAX_CONTAINER_NAME - suffix.len()])
}

/// Prüft die Tool-Auswahl und liefert sie ohne Doppelte in fester
/// Reihenfolge.
///
/// # Errors
/// Unbekannte Kennung.
pub fn normalize_tools(tools: &[String]) -> Result<Vec<String>, String> {
    if let Some(unknown) = tools
        .iter()
        .find(|t| !PHP_TOOLS.iter().any(|k| k.id == t.as_str()))
    {
        return Err(format!("Unbekanntes Tool: {unknown}"));
    }
    Ok(PHP_TOOLS
        .iter()
        .filter(|k| tools.iter().any(|t| t == k.id))
        .map(|k| k.id.to_string())
        .collect())
}

/// Prüft die eigenen Containerfile-Zeilen und vereinheitlicht Zeilenenden.
///
/// `FROM` ist nicht erlaubt: Die Basis (PHP mit Erweiterungen) bleibt.
///
/// # Errors
/// Zu lang, Steuerzeichen oder `FROM`.
pub fn normalize_extra(extra: &str) -> Result<String, String> {
    let extra = extra.replace("\r\n", "\n");
    let extra = extra.trim();
    if extra.len() > MAX_EXTRA_LEN {
        return Err(format!(
            "Die eigenen Zeilen sind zu lang (höchstens {MAX_EXTRA_LEN} Zeichen)."
        ));
    }
    if extra.chars().any(|c| c.is_control() && !"\n\t".contains(c)) {
        return Err("Die eigenen Zeilen enthalten Steuerzeichen.".into());
    }
    let has_from = extra.lines().any(|line| {
        line.split_whitespace()
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case("from"))
    });
    if has_from {
        return Err("„FROM“ ist nicht erlaubt – die PHP-Basis ist vorgegeben.".into());
    }
    Ok(extra.to_string())
}

/// Containerfile des Projekt-Images; `None`, wenn das Basis-Image genügt.
pub fn project_containerfile(version: &str, tools: &[String], extra: &str) -> Option<String> {
    let snippets: String = PHP_TOOLS
        .iter()
        .filter(|k| tools.iter().any(|t| t == k.id))
        .map(|k| k.snippet)
        .collect();
    if snippets.is_empty() && extra.is_empty() {
        return None;
    }
    let mut file = format!("FROM {}\n{snippets}", php_image(version));
    if !extra.is_empty() {
        file.push_str(extra);
        file.push('\n');
    }
    Some(file)
}

/// Name des Projekt-Images; der Tag ändert sich mit dem Inhalt.
pub fn project_image(project: &str, containerfile: &str) -> String {
    format!(
        "{PROJECT_IMAGE_PREFIX}{project}-{:08x}",
        fnv1a(containerfile.as_bytes())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn container_names_are_per_project_and_fit_a_dns_label() {
        assert_eq!(php_container_name("8.6", "shop1"), "taurigon-php86-shop1");
        let a = php_container_name("8.6", &format!("{}a", "x".repeat(62)));
        let b = php_container_name("8.6", &format!("{}b", "x".repeat(62)));
        assert_eq!(a.len(), 63);
        assert_ne!(a, b);
    }

    #[test]
    fn tools_are_allowlisted_and_ordered() {
        assert_eq!(
            normalize_tools(&strings(&["wpcli", "node", "node"])).unwrap(),
            ["node", "wpcli"]
        );
        assert!(normalize_tools(&strings(&["curl; rm"])).is_err());
    }

    #[test]
    fn extra_lines_cannot_replace_the_base() {
        assert_eq!(
            normalize_extra(" RUN a\r\nRUN b\n").unwrap(),
            "RUN a\nRUN b"
        );
        for bad in ["FROM alpine", "RUN a\n  from x AS y", "RUN \u{1b}"] {
            assert!(normalize_extra(bad).is_err(), "{bad:?}");
        }
        assert!(normalize_extra(&"x".repeat(MAX_EXTRA_LEN + 1)).is_err());
    }

    #[test]
    fn containerfile_only_when_something_is_selected() {
        assert_eq!(project_containerfile("8.6", &[], ""), None);
        let file = project_containerfile("8.6", &strings(&["node"]), "RUN true").unwrap();
        assert!(file.starts_with(&format!("FROM {}\n", php_image("8.6"))));
        assert!(file.ends_with("nodejs npm\nRUN true\n"), "{file}");
        assert_ne!(
            project_image("shop", &file),
            project_image("shop", "FROM x\n")
        );
    }
}
