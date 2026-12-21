<div align="center">

<img src="images/app-logo.jpeg" alt="Taurigon Logo" width="360">

Eine moderne GUI zur Verwaltung containerbasierter Entwicklungsumgebungen –
inspiriert von Laragon, gebaut für Linux, ohne Root-Rechte.

[![Status](https://img.shields.io/badge/status-in%20development-orange)]()
[![Tauri](https://img.shields.io/badge/Tauri-2-blue)]()
[![License](https://img.shields.io/badge/license-MIT-green)]()

</div>

---

## ✨ Was ist Taurigon?

Taurigon vereinfacht die Verwaltung lokaler Webentwicklungsumgebungen unter
Linux. Statt Dienste mühsam per `systemctl` und Root-Rechten zu jonglieren,
laufen alle Dienste als **rootless Container** (Podman/Docker) – gesteuert über
eine aufgeräumte grafische Oberfläche.

### Kernphilosophie

- 🔒 **Rootless first** – so wenig Rechte wie möglich, kein `sudo` für den Alltag
- 📦 **Container statt Systemdienste** – reproduzierbar, isoliert, sauber
- 🎯 **`.localhost`-Domains** – ohne `/etc/hosts`-Gefummel
- ⚡ **Nativ & schnell** – Rust-Backend, winzige Binary

---

## 🚀 Features

### ✅ Bereits verfügbar

- **Systemerkennung** – Container-Engine (Podman/Docker), Distribution,
  SELinux-Status, Rootless-Fähigkeit
- **Dienstverwaltung** – MariaDB, PostgreSQL, Redis: starten, stoppen,
  neustarten, entfernen – alles per Klick
- **Status-Monitoring** – farbige Live-Indikatoren, Port-Anzeige
- **Anpassbare Ports** – Host-Port jedes Dienstes und des Proxys direkt auf
  der Dienste-Seite ändern; belegte Ports werden vorher erkannt
- **Datenpersistenz** – Volumes überleben Container-Neustarts
- **Projektverwaltung** – PHP-/statische Projekte anlegen, im Editor oder
  Browser öffnen
- **Web-Stack** – Nginx-Reverse-Proxy für `.localhost`-Domains (Standard-Port
  8080, anpassbar), geteilte PHP-FPM-Container (8.2 bis 8.6, Standard 8.5; 8.2 als veraltet markiert); auf der
  Dienste-Seite mit Status, Start/Stopp und Entfernen einzelner Komponenten
- **HTTPS via mkcert** – lokal vertrauenswürdiges Zertifikat pro Projekt,
  HTTPS-Port des Proxys Standard 8443 (anpassbar); die lokale CA lässt sich
  aus den Einstellungen heraus im Terminal-Dock installieren; unter WSL
  trägt Taurigon sie per Klick zusätzlich in den Windows-Zertifikatsspeicher
  ein
- **Datenbank-Wizard** – Datenbanken und Benutzer in MariaDB/PostgreSQL anlegen
- **Integriertes Terminal** – Dock mit Tabs, Shell im Projektverzeichnis
- **Einstellungen** – Projekt-Standards, Terminal, Fenster und Skalierung
  (Klein 100 %, Mittel 125 %, Groß 150 % oder eigener Wert 100–250 %),
  Engine-Wahl
- **Moderne UI** – Dark/Light-Theme, wählbare Akzentfarben, Vektor-Icons

### 🚧 In Arbeit / Geplant

- Projekt-Templates (Laravel, WordPress)

👉 Vollständige Planung in der [Roadmap](docs/ROADMAP.md).

---

## 🧰 Tech-Stack

| Bereich | Technik |
|---|---|
| **Desktop-Rahmen** | Tauri 2 |
| **Backend** | Rust (≥ 1.92), tokio, rusqlite (SQLite gebündelt), portable-pty |
| **Frontend** | SvelteKit mit Svelte 5, **JavaScript** (Typen per JSDoc, kein TypeScript) |
| **Styling** | Tailwind CSS 4 über `@tailwindcss/vite` (Konfiguration in `src/app.css`) |
| **Build** | Vite, Bun als Paketmanager |
| **UI-Bausteine** | Lucide-Icons, xterm.js fürs Terminal |

Abhängigkeiten werden bewusst klein gehalten; die npm-Pakete sind in
`package.json` auf feste Versionen gepinnt.

---

## 📋 Voraussetzungen

| Komponente | Empfehlung | Hinweis |
|---|---|---|
| **OS** | Arch / CachyOS / Fedora | Debian später |
| **Container-Engine** | Podman (rootless) | Docker als Fallback |
| **Podman-Setup** | rootless konfiguriert | `subuid`/`subgid` gesetzt |
| **mkcert** (optional) | für HTTPS | z. B. `sudo pacman -S mkcert`, `sudo dnf install mkcert` oder `sudo apt install mkcert libnss3-tools`; danach einmal `mkcert -install` |
| **xdg-utils** | für „Öffnen“ / „Ordner öffnen“ | stellt `xdg-open` bereit; unter WSL reicht es an den Windows-Standardbrowser bzw. Explorer weiter |

> 💡 Podman wird empfohlen, da es standardmäßig rootless und damit sicherer
> läuft. Docker funktioniert, benötigt aber meist die `docker`-Gruppe
> (root-äquivalent).

> 🪟 **Unter WSL:** Der Browser läuft meist unter Windows, `mkcert -install`
> erreicht aber nur die Linux-Trust-Stores. Für HTTPS die CA zusätzlich unter
> Einstellungen → „HTTPS / SSL“ → „CA in Windows eintragen“ in den
> Windows-Zertifikatsspeicher des Benutzers übernehmen (keine Admin-Rechte).
> Windows zeigt einen Bestätigungsdialog: den Thumbprint mit dem in Taurigon
> angezeigten vergleichen, mit „Ja“ bestätigen und danach den Browser neu
> starten. Der Button erscheint nur, wenn CAROOT und `rootCA.pem` dir gehören
> und nicht für andere beschreibbar sind. Startet WSL
> keine Windows-Programme mehr (Fehler „Exec format error“), hilft
> `sudo systemctl restart systemd-binfmt` oder in Windows `wsl --shutdown`.

Zum Bauen aus dem Quellcode zusätzlich:

| Komponente | Version / Hinweis |
|---|---|
| **Rust** | ≥ 1.92, mit `rustfmt` und `clippy` |
| **Bun** | Paketmanager & Runtime fürs Frontend |
| **Tauri-System-Pakete** | WebKitGTK 4.1 u. a., siehe [Entwicklung](docs/DEVELOPMENT.md#system-dependencies-tauri) |

---

## 🏁 Quick Start

```bash
# Repository klonen
git clone https://github.com/cherzlieb/taurigon.git
cd taurigon

# Frontend-Dependencies installieren
bun install

# App im Entwicklungsmodus starten
bun run tauri dev
```

### Wichtige Befehle

| Befehl | Zweck |
|---|---|
| `bun run tauri dev` | App im Dev-Modus starten |
| `bun run tauri build` | Produktions-Build |
| `bun run check` | Alle Prüfungen: `cargo fmt --check`, `cargo clippy`, `cargo test`, `bun test`, Frontend-Build |

Details, Code-Konventionen und Tests in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

---

## 🔐 Sicherheit

Taurigon ist ein Werkzeug für die **lokale Entwicklung**:

- **Nur lokal erreichbar** – alle Container-Ports (Standard: MariaDB 8306,
  PostgreSQL 8432, Redis 8379, Proxy 8080 bzw. 8443 für HTTPS; auf der Dienste-Seite
  anpassbar, 1024–65535) werden ausschließlich an `127.0.0.1` gebunden und
  sind aus dem Netzwerk nicht erreichbar. Sie antworten nur über
  IPv4-Loopback (`127.0.0.1`), nicht über `::1`.
- **Fremde Container bleiben unangetastet** – entfernt oder für einen
  Port-Wechsel neu erzeugt werden nur Container mit dem Label
  `taurigon=true`.
- **Standardpasswörter nur für die Entwicklung** – MariaDB (`root`/`root`) und
  PostgreSQL (`postgres`/`postgres`) laufen mit festen Standardzugängen, Redis
  ohne Passwort. Für Produktivdaten oder öffentlich erreichbare Systeme ist
  Taurigon nicht gedacht.
- **Geprüfte Eingaben** – Projekt-, Datenbank- und Benutzernamen, Projekttyp
  und PHP-Version werden gegen Allowlists geprüft; Datenbank-Befehle laufen
  ohne Shell. „Öffnen“ öffnet nur lokale Projekt-URLs (`localhost`,
  `*.localhost`, `127.0.0.1`).
- **mkcert-CA-Schlüssel schützen** – Wer `rootCA-key.pem` (im Ordner von
  `mkcert -CAROOT`) lesen kann, kann Zertifikate ausstellen, denen alle
  Browser mit dieser CA vertrauen – unter WSL auch die Windows-Browser. Die
  Datei nie teilen.

> ⚠️ **Upgrade-Hinweis:** Container, die mit einer älteren Version angelegt
> wurden, sind noch an alle Netzwerk-Interfaces (`0.0.0.0`) gebunden. Sie müssen einmal entfernt und neu
> erstellt werden – die Daten in den Volumes bleiben erhalten. Details im
> [Changelog](CHANGELOG.md).
