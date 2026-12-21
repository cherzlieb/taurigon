# 🗺️ Roadmap

Geplante Meilensteine und Features. Abgeschlossenes wandert ins
[Changelog](../CHANGELOG.md).

**Legende:** ✅ fertig · 🚧 in Arbeit · ⬜ geplant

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
- ✅ PHP-FPM-Container (8.2 – 8.6, geteilt; seit 8.5/8.6 mit Support-Status)
- ✅ „Im Browser öffnen" für Projekte
- ✅ Integriertes Terminal (Basis)

## Step 2 – Komfort 🚧

- ✅ Datenbank-Wizard (DB + User + Rechte)
- ⬜ SSL-Zertifikate via mkcert
- ⬜ Terminal-Politur
- ⬜ Erweiterte Einstellungen
- ✅ Bessere Lösch-Dialoge
- ✅ Ports pro Dienst anpassbar (inkl. Belegt-Prüfung)
- ✅ Web-Stack-Komponenten einzeln entfernen

## Step 3 – Projekt-Templates ⬜

- ⬜ Laravel-Template
- ⬜ WordPress-Template
- ⬜ Benutzerdefinierte Templates
- ⬜ Image-/Service-Katalog (statt Systempakete)
- ⬜ Autostart via `systemctl --user` + linger

## Step 4 – Politur & Release ⬜

- ⬜ Onboarding-Wizard (fehlende Voraussetzungen erklären)
- ⬜ Tray-Integration
- ⬜ Fedora-Support final testen (SELinux/`:Z`)
- ✅ Lokales Prüfskript `bun run check` (fmt, clippy, Tests, Build) – bewusst kein CI
- ✅ Härtung: Ports nur an `127.0.0.1`, Allowlists für Eingaben, CSP
- ⬜ Packaging (AppImage / Flatpak)
- ⬜ Open-Source-Vorbereitung (Lizenz, Contributing-Guide)

## Step 5 – Optional / Zukunft ⬜

- ⬜ Windows-Support (WSL2-Backend)
- ⬜ Weitere Dienste (MongoDB, Elasticsearch, …)
- ⬜ Projekt-Import (bestehende Verzeichnisse einbinden)

---

## Offene Design-Fragen

- **Pull-Progress:** Aktuell werden Images synchron gepullt.
  Später: Live-Progress via Tauri-Events.
- **Netzwerk-Isolation:** Aktuell ein globales Netzwerk. Optional später
  Sub-Netzwerke pro Projekt.
- **Terminal-Kontext:** Läuft auf dem Host. Optional später „im Container
ausführen"-Modus für composer/php im Container-Kontext.
