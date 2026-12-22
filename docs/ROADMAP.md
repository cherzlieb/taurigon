# 🗺️ Roadmap

Geplante Meilensteine und Features. Abgeschlossenes wandert ins
[Changelog](../CHANGELOG.md).

**Legende:** ✅ fertig · 🚧 in Arbeit · ⬜ geplant · 💡 Idee (noch nicht geplant)

---

## Step 0 – Fundament ✅

- ✅ Projekt-Scaffold (Tauri 2 + SvelteKit, seit 0.2.0 JavaScript + Tailwind 4)
- ✅ Systemerkennung (Engine, Distro, SELinux, Rootless)
- ✅ Container-Engine-Abstraktion (Podman/Docker)
- ✅ Gemeinsames Container-Netzwerk

## Step 1 – MVP „Es läuft" ✅

- ✅ Dienstverwaltung (MariaDB, PostgreSQL, Redis)
- ✅ Status-Monitoring mit farbigen Indikatoren
- ✅ Datenpersistenz über Volumes
- ✅ Projektverwaltung (anlegen, auflisten, löschen)
- ✅ Editor-Integration (Projekt im Editor öffnen)
- ✅ Nginx-Reverse-Proxy für `.localhost`-Domains
- ✅ PHP-FPM-Container (8.2 – 8.6; seit 8.5/8.6 mit Support-Status)
- ✅ „Im Browser öffnen" für Projekte
- ✅ Integriertes Terminal (Basis)

## Step 2 – Komfort ✅

- ✅ Datenbank-Wizard (DB + User + Rechte)
- ✅ SSL-Zertifikate über eine eigene lokale CA (pro Projekt, HTTPS-Proxy-Port 8443, Eintragen aus den Einstellungen; unter WSL zusätzlich per Klick in den Windows-Zertifikatsspeicher)
- ✅ Terminal-Politur (Tabs mit mehreren Sitzungen, Schriftgröße/Farbschema/Shell, Neustart)
- ✅ Fenster-Einstellungen (Modus, gängige Größen oder eigene, eigene Titelleiste, Skalierung per Schnellwahl Klein/Mittel/Groß = 100/125/150 % oder eigener Wert 100–250 %)
- ✅ „Öffnen“/„Ordner öffnen“ mit verständlichen Fehlermeldungen (inkl. Hinweis bei ausgefallenem WSL-Interop)
- ✅ Erweiterte Einstellungen (Projekt-Standards, Terminal, Autostart/Refresh, Engine-Wahl)
- ✅ Bessere Lösch-Dialoge
- ✅ Ports pro Dienst anpassbar (inkl. Belegt-Prüfung)
- ✅ Web-Stack-Komponenten einzeln entfernen
- ✅ Web-Stack-Komponenten einzeln starten/stoppen, Logs-Reiter

## Step 3 – Alltagstauglich & Politur ⬜

- ✅ PHP-Erweiterungen (pdo_mysql, mysqli, pdo_pgsql, redis, mbstring, gängige weitere) und Composer in den PHP-Containern
- ✅ Eigener PHP-Container je Projekt (auch bei gleicher PHP-Version) mit ankreuzbaren Tools und eigenen Containerfile-Zeilen
- ⬜ Composer einfacher nutzen: direkt am Projekt aufrufen und Abhängigkeiten anpassen, ohne `podman exec` von Hand
- ⬜ Fortschritt beim Image-Download (Live-Anzeige über Tauri-Events)
- ⬜ Onboarding: Voraussetzungen beim ersten Start prüfen und erklären
- ⬜ Praxistest der eigenen CA (Windows/WSL, Linux-Browser)
- ⬜ Fedora-Support final testen (SELinux/`:Z`)
- ✅ `LICENSE`-Datei (MIT)
- ✅ Lokales Prüfskript `bun run check` (fmt, clippy, Tests, Build) – bewusst kein CI
- ✅ Härtung: Ports nur an `127.0.0.1`, Allowlists für Eingaben, CSP

## Step 4 – Projekte & Templates ⬜

- ⬜ Web-Verzeichnis je Projekt (z. B. `public/`), Voraussetzung für Shopware und Laravel
- ⬜ Laravel-Template
- ⬜ WordPress-Template
- ⬜ Benutzerdefinierte Templates
- ⬜ Projekt-Import (bestehende Verzeichnisse einbinden)

## Step 5 – Release ⬜

- ⬜ Packaging (AppImage; Flatpak prüfen)
- ⬜ Tray-Integration
- ⬜ Contributing-Guide
- ⬜ Test unter Debian/Ubuntu

## Später ⬜

- ⬜ Autostart via `systemctl --user` + linger
- ⬜ Weitere Dienste (MongoDB, Elasticsearch, …)
- ⬜ Natives Windows (unter WSL läuft Taurigon bereits)

---

## Ideen 💡

Noch nicht geplant – erst bewerten, dann ggf. in einen Step aufnehmen.

- 💡 **Image-/Service-Katalog** (statt Systempakete).
- 💡 **Eigene Dienste aus beliebigen Images:** Image:Tag, Ports,
  Umgebungsvariablen und Volume selbst festlegen; Taurigon legt den Container
  wie die Katalog-Dienste an (Label, nur `127.0.0.1`, Port-Prüfung). Der
  bestehende Dienst-Katalog könnte darauf als Vorlagen aufbauen.
  Voraussetzung: gemeinsamer Container-Lebenszyklus für `services` und `web`.
- 💡 **Docker-Hub-Suche:** Images und Tags über die vorhandene CLI suchen
  (`podman search`, `--list-tags`), ohne zusätzliche HTTP-Crate. Anonyme
  Rate-Limits beachten; offline bleibt die manuelle Eingabe.
- 💡 **Eigene Dockerfiles:** Image aus einem Projektordner bauen
  (`podman/docker build`). Braucht Live-Ausgabe per Tauri-Events (wie der
  Download-Fortschritt in Step 3).
- 💡 **Compose-Dateien:** Ein direktes `compose up` würde die Härtung umgehen
  (Ports auf `0.0.0.0`, `privileged`, Host-Mounts, kein Taurigon-Label) und
  hängt vom installierten Compose-Werkzeug ab. Denkbar wäre ein „Compose
  importieren“, das nur Image, Ports, Variablen und Volumes übernimmt und
  daraus eigene Dienste macht.

---

## Offene Design-Fragen

- **Netzwerk-Isolation:** Aktuell ein globales Netzwerk. Optional später
  Sub-Netzwerke pro Projekt.
- **Terminal-Kontext:** Läuft auf dem Host. Optional später „im Container
ausführen"-Modus für composer/php im Container-Kontext.
