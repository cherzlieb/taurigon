# 📄 CHANGELOG.md

Alle nennenswerten Änderungen an diesem Projekt werden hier dokumentiert.

Format orientiert an [Keep a Changelog](https://keepachangelog.com/de/1.1.0/),
Versionierung nach [SemVer](https://semver.org/lang/de/).

---

## [Unreleased]

### Hinzugefügt

- Eigener Bestätigungsdialog (`ConfirmDialog.svelte`, Store `dialog.js` mit
  Promise-API `confirmDialog()`); per Tastatur bedienbar (Fokus startet auf
  „Abbrechen“, Escape bricht ab, Fokus bleibt im Dialog); Schutz gegen
  versehentliches Bestätigen per Doppelklick auf den Auslöser
- Erste Frontend-Tests (`src/lib/stores/dialog.test.js`, ohne Zusatzpaket);
  `bun run check` führt sie per `bun test` mit aus

### Geändert

- Lösch-Abfragen für Dienste, Projekte und Datenbanken nutzen den neuen
  Dialog statt verketteter `confirm()`-Aufrufe. Bei Diensten und Projekten
  gibt es eine Checkbox „Persistente Daten ebenfalls löschen“ bzw.
  „Projektdateien ebenfalls löschen“ (standardmäßig aus); der Button-Text
  passt sich an

### Behoben

- Fehler beim Löschen von Projekten und Datenbanken werden jetzt angezeigt
  statt stillschweigend verschluckt

---

## [0.2.0] – 

### Hinzugefügt

- Nginx-Reverse-Proxy für `.localhost`-Domains (Port 8080)
- PHP-FPM-Container pro Version (8.2/8.3/8.4, geteilt)
- vHost-Generator (PHP & statisch)
- Projekte im Browser öffnen
- Live-Reload bei Projekt-Änderungen (kein Neustart nötig)
- Default-vHost (404 für unbekannte Domains)
- Integriertes Terminal mit Projektkontext
- Datenbank-Wizard: Datenbanken in MariaDB/PostgreSQL auflisten, anlegen und
  löschen, Benutzer mit Rechten auf eine Datenbank anlegen
- `bun run check` (Skript `scripts/check.sh`): führt `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings`, `cargo test` und
  `bun run build` aus – als lokale Prüfung vor dem Commit
- Rust-Unit-Tests als `#[cfg(test)]`-Module in den Quelldateien
- Content-Security-Policy (CSP) für das App-Fenster (`tauri.conf.json`)

### Geändert

- Frontend von TypeScript auf **JavaScript** umgestellt: Stores als
  `.js`-Dateien, Typen per JSDoc, `jsconfig.json` statt `tsconfig.json`
- Umstieg auf **Tailwind CSS 4** über das Vite-Plugin `@tailwindcss/vite`;
  die Konfiguration steht jetzt in `src/app.css`
- Abhängigkeiten in `package.json` auf feste Versionen gepinnt
- Minimale Rust-Version (`rust-version`) auf 1.92 angehoben
- Versionsnummer in `package.json`, `Cargo.toml` und `tauri.conf.json`
  einheitlich auf 0.2.0

### Entfernt

- TypeScript, `tsconfig.json` und `svelte-check` (damit auch die bisherige
  Typprüfung per `bun run check`)
- `tailwind.config.js` und `postcss.config.js`
- `src-tauri/src/lib.rs` (ungenutzter Rest aus dem Tauri-Template)
- GitHub-Actions-Workflows; es gibt bewusst kein CI mehr, geprüft wird lokal
  mit `bun run check`

### Sicherheit

- **Ports nur noch lokal:** Alle Container-Ports (MariaDB, PostgreSQL, Redis,
  Nginx-Proxy) werden nur noch an `127.0.0.1` gebunden statt an alle
  Netzwerk-Interfaces. Vorher waren die Datenbanken mit den
  Standardpasswörtern (`root` bzw. `postgres`) aus dem ganzen Netz erreichbar.
- **Keine Injection beim Anlegen von DB-Benutzern:** Datenbanken und Benutzer
  werden ohne Shell angelegt (SQL als eigenes Argument für `mariadb -e` bzw.
  `psql -c`). Datenbank- und Benutzernamen werden per Allowlist geprüft
  (`^[A-Za-z_][A-Za-z0-9_]{0,62}$`), Passwörter dürfen keine Steuerzeichen
  enthalten und werden escaped. Das Passwort erscheint nicht mehr in
  Fehlermeldungen.
- **Projektdaten geprüft:** Projekttyp (`php`, `static`) und PHP-Version
  (8.2/8.3/8.4) werden gegen Allowlists geprüft; Projektnamen dürfen nur
  `a-z`, `0-9` und `-` enthalten (1–63 Zeichen, kein Bindestrich am Anfang
  oder Ende).
- **„Im Browser öffnen“** (`cmd_open_url`) öffnet nur noch `http://`- und
  `https://`-URLs.
- **CSP** für das App-Fenster gesetzt (siehe oben).

### Upgrade-Hinweis

Bereits angelegte Container behalten ihre alte Port-Bindung an `0.0.0.0`.
Sie müssen **einmal entfernt und neu erstellt** werden; die Daten in den
Volumes unter `~/.local/share/taurigon/volumes/` bleiben dabei erhalten.

```bash
# Alle Taurigon-Container entfernen (Daten bleiben erhalten)
podman rm -f $(podman ps -aq --filter "label=taurigon=true")
```

Bei Docker `docker` statt `podman` verwenden. Danach die Dienste und die
Web-Umgebung in der App wieder starten – die Container werden dabei mit der
neuen Bindung angelegt.

- Die Ports sind danach nur noch über IPv4-Loopback (`127.0.0.1`) erreichbar,
  nicht über `::1` und nicht von anderen Rechnern.
- Projekte, deren gespeicherte Daten die neuen Regeln verletzen (z. B. ein
  Name mit Großbuchstaben), werden beim Schreiben der vHost-Configs
  übersprungen; im Log erscheint eine Warnung.

---

## [0.1.0] – Fundament & MVP-Kern

### Hinzugefügt

**Systemerkennung**
- Automatische Erkennung der Container-Engine (Podman/Docker) inkl. Version
- Rootless-/Root-Modus-Erkennung
- Distributions- und SELinux-Erkennung (Feature-Detection)

**Container-Engine**
- Engine-Abstraktion (`ContainerEngine`-Trait) für Podman & Docker
- Gemeinsames Container-Netzwerk (`taurigon-net`)
- Automatisches `:Z`-Flag bei aktivem SELinux

**Dienstverwaltung**
- MariaDB, PostgreSQL, Redis: starten, stoppen, neustarten, entfernen
- Live-Status mit farbigen Indikatoren und Port-Anzeige
- Datenpersistenz über benannte Volume-Verzeichnisse
- Optionales Löschen inkl. persistenter Daten

**Projektverwaltung**
- PHP- und statische Projekte anlegen (mit Verzeichnis-Scaffolding)
- Automatische `.localhost`-Domain-Zuweisung
- Projektliste mit Metadaten
- Projekt im konfigurierten Editor öffnen
- Löschen (optional inkl. Dateien)
- SQLite-Persistenz der Projekt-Metadaten

**Benutzeroberfläche**
- Sidebar-Navigation (Dashboard, Dienste, Projekte, Datenbanken, Einstellungen)
- Dark-/Light-Theme mit Persistenz
- Wählbare Akzentfarbe (10 Farben)
- Konfigurierbarer Editor-Befehl
- Stale-While-Revalidate für flüssige Navigation
- Wiederverwendbare Custom-Select-Komponente (Theme-konform)

### Technisches
- Tauri 2 + SvelteKit + TailwindCSS
- Zentraler App-State (SQLite + gecachte SystemInfo)
- Async Container-Operationen (tokio)
