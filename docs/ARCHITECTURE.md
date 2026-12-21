# 🏛️ Architektur

Dieses Dokument beschreibt den technischen Aufbau von Taurigon und die
zentralen Design-Entscheidungen.

---

## Überblick

```
┌─────────────────────────────────────────────┐
│  Frontend (SvelteKit, JS + Tailwind 4)      │
│  Dashboard · Dienste · Projekte             │
│  Datenbanken · Einstellungen · Terminal     │
└───────────────────┬─────────────────────────┘
                    │ Tauri IPC (invoke/events)
┌───────────────────▼─────────────────────────┐
│  Rust Backend (Tauri)                       │
│  ┌───────────────────────────────────────┐  │
│  │ ContainerEngine (trait)               │  │
│  │   ├─ PodmanEngine                     │  │
│  │   └─ DockerEngine                     │  │
│  ├───────────────────────────────────────┤  │
│  │ ServiceManager   (Dienste-Container)  │  │
│  │ WebManager       (Proxy + PHP-FPM)    │  │
│  │ DatabaseManager  (DBs + Benutzer)     │  │
│  │ ProjectManager   (Projekt-CRUD)       │  │
│  │ TerminalManager  (PTY-Sessions)       │  │
│  │ SystemInspector  (Umgebungserkennung) │  │
│  └───────────────────────────────────────┘  │
│  State: SQLite + gecachte SystemInfo        │
└─────────────────────────────────────────────┘
```

Das Frontend ist in **JavaScript** geschrieben (Typen per JSDoc, kein
TypeScript) und nutzt **Tailwind CSS 4** über das Vite-Plugin
`@tailwindcss/vite`. Das Backend ist eine reine Binary-Crate mit `main.rs` als
Einstiegspunkt (keine `lib.rs`).

---

## Zentrale Design-Entscheidungen

### 1. Container statt Systemdienste

**Entscheidung:** Alle Dienste laufen als rootless Container (Podman/Docker), nicht als System-Dienste via `systemctl`.

**Begründung:** Das Kernziel ist der rootless-Betrieb. Systemdienste, das Editieren von `/etc/hosts` und das Binden privilegierter Ports erfordern alle Root-Rechte. Container lösen das elegant im User-Kontext.

### 2. Engine-Abstraktion via Trait

**Entscheidung:** Ein `ContainerEngine`-Trait kapselt alle Container-Operationen; Podman und Docker sind austauschbare Implementierungen.

**Begründung:** Podman und Docker haben eine fast identische CLI. Der Trait erlaubt es dem Rest der App, engine-unabhängig zu arbeiten. Die gemeinsame CLI-Logik liegt zentral, die Implementierungen delegieren nur.

### 3. `.localhost` statt `.test`

**Entscheidung:** Projekt-Domains nutzen `*.localhost`.

**Begründung:** `*.localhost` wird von `systemd-resolved` automatisch auf `127.0.0.1` aufgelöst – **ohne** Eintrag in `/etc/hosts` (der Root bräuchte). `.test` würde dnsmasq/NSS-Konfiguration mit Root erfordern.

### 4. Reverse-Proxy-Pattern

**Entscheidung:** Ein zentraler Nginx-Container routet alle Projekt-Domains über einen einzigen Port (8080; 8443 für HTTPS ist mit mkcert geplant).

**Begründung:** Statt jedem Projekt einen eigenen Port zu geben, genügt ein Eingang. Neue Projekte = neue vHost-Config + Reload, kein neuer Port.

### 5. Feature-Detection statt Distro-Detection

**Entscheidung:** Systemeigenschaften werden über tatsächliche Fähigkeiten geprüft (z. B. SELinux via `/sys/fs/selinux/enforce`), nicht über die Distro.

**Begründung:** Robuster gegenüber untypischen Setups (z. B. SELinux auf Arch nachgerüstet). Das `:Z`-Volume-Flag wird nur gesetzt, wenn SELinux wirklich enforcing ist.

### 6. Geteilte PHP-FPM-Container

**Entscheidung:** Ein PHP-FPM-Container pro Version bedient alle Projekte dieser Version.

**Begründung:** Effizienter als ein Container pro Projekt (weniger Ressourcen). Entspricht dem Vorgehen von Laragon/Valet. Die Trennung erfolgt über den Proxy.

### 7. Nur lokal erreichbar, Eingaben per Allowlist

**Entscheidung:** Alle Container-Ports werden ausschließlich an `127.0.0.1` gebunden (`PUBLISH_HOST` in `engine/mod.rs`). Eingaben aus dem Frontend, die in Container-Befehle, SQL, Dateinamen oder Nginx-Configs einfließen, werden im Backend gegen Allowlists geprüft. Befehle laufen ohne Shell (Argument-Listen).

**Begründung:** Die Dienste laufen mit Standardpasswörtern (MariaDB `root`, PostgreSQL `postgres`) und sind nur für die lokale Entwicklung gedacht. Aus dem Netzwerk dürfen sie nicht erreichbar sein. Die Allowlists verhindern Shell- und SQL-Injection:

| Eingabe | Regel | Ort |
|---|---|---|
| Projektname | `a-z`, `0-9`, `-`; 1–63 Zeichen, kein `-` am Rand | `projects/mod.rs` (`validate_name`) |
| Projekttyp | `php` oder `static` | `projects/mod.rs` (`validate_project_type`) |
| PHP-Version | `8.2`, `8.3`, `8.4` | `web/catalog.rs` (`PHP_VERSIONS`) |
| DB-/Benutzername | `^[A-Za-z_][A-Za-z0-9_]{0,62}$` | `database/mod.rs` (`validate_ident`) |
| DB-Passwort | nicht leer, keine Steuerzeichen; wird escaped | `database/mod.rs` (`validate_password`) |
| URL für „Im Browser öffnen“ | nur `http://` / `https://` | `commands.rs` (`cmd_open_url`) |

Zusätzlich setzt `tauri.conf.json` eine Content-Security-Policy für das App-Fenster.

---

## Projektstruktur

```
taurigon/
├── src/                          # Frontend (SvelteKit, JavaScript)
│   ├── lib/
│   │   ├── components/           # Wiederverwendbare UI-Komponenten (.svelte)
│   │   └── stores/               # Zustandsverwaltung (Svelte Stores, .js)
│   ├── routes/                   # Seiten (Dateibasiertes Routing)
│   ├── app.html
│   └── app.css                   # Tailwind-4-Einstieg + Theme (@theme)
│
├── scripts/
│   └── check.sh                  # Lokale Prüfungen (bun run check)
├── package.json                  # Frontend-Abhängigkeiten (gepinnt), Skripte
├── jsconfig.json                 # Editor-Typprüfung (checkJs), Alias #lib
├── vite.config.js                # Vite + SvelteKit + @tailwindcss/vite
│
└── src-tauri/                    # Backend (Rust)
    ├── src/
    │   ├── main.rs               # Einstiegspunkt, Command-Registrierung
    │   ├── commands.rs           # Tauri-Commands (Frontend-Brücke)
    │   ├── state.rs              # Globaler App-State (DB + SystemInfo)
    │   ├── db/                   # SQLite-Zugang & Migrationen
    │   ├── database/             # Datenbanken & Benutzer in MariaDB/PostgreSQL
    │   │   └── mod.rs            #   DatabaseManager
    │   ├── engine/               # Container-Engine-Abstraktion
    │   │   ├── mod.rs            #   Trait + geteilte Logik + Factory
    │   │   ├── podman.rs
    │   │   └── docker.rs
    │   ├── services/             # Dienst-Verwaltung
    │   │   ├── mod.rs            #   ServiceManager
    │   │   └── catalog.rs        #   Dienst-Definitionen
    │   ├── projects/             # Projekt-Verwaltung
    │   │   ├── mod.rs            #   ProjectManager
    │   │   └── model.rs          #   Datenmodell
    │   ├── web/                  # Web-Stack
    │   │   ├── mod.rs            #   WebManager (Proxy + PHP-FPM)
    │   │   ├── catalog.rs        #   Images, Ports, PHP-Versionen
    │   │   └── vhost.rs          #   Nginx-vHost-Generator
    │   ├── terminal/             # Integriertes Terminal
    │   │   └── mod.rs            #   TerminalManager (PTY)
    │   └── system/               # Umgebungserkennung
    │       ├── mod.rs
    │       └── inspector.rs
    ├── Cargo.toml
    └── tauri.conf.json           # App-Konfiguration inkl. CSP
```

Rust-Unit-Tests stehen als `#[cfg(test)]`-Module direkt in den jeweiligen
Quelldateien (siehe [DEVELOPMENT.md](DEVELOPMENT.md#tests-schreiben)).

---

## Datenablage (XDG-konform)

```
~/.local/share/taurigon/
├── taurigon.db           # SQLite: Projekt-Metadaten
├── projects/             # Projekt-Dateien
│   └── <name>/
├── nginx/
│   └── conf.d/           # Generierte vHost-Configs (pro Projekt + Default)
└── volumes/              # Persistente Dienst-Daten
    ├── mariadb/
    ├── postgres/
    └── redis/
```

Nutzereinstellungen (Theme, Akzentfarbe, Editor-Befehl) liegen im `localStorage` des Frontends.

---

## Frontend-Konzepte

### Stale-While-Revalidate

Daten (Systeminfo, Dienste, Projekte) werden in modulweiten Svelte-Stores gehalten. Beim Navigieren zwischen Seiten bleibt der Zustand erhalten: gecachte Daten werden sofort angezeigt, während im Hintergrund aktualisiert wird. Das verhindert Flackern und Neu-Laden bei jedem Seitenwechsel.

### Custom-Komponenten

Native HTML-Controls (z. B. `<select>`) rendern unter WebKitGTK nicht theme-konform. Deshalb existieren eigene Komponenten (`Select.svelte`) mit voller Styling-Kontrolle.

Aus demselben Grund ersetzt `ConfirmDialog.svelte` das native `confirm()`. Die Komponente ist einmal global im Layout eingebunden; Stores öffnen den Dialog über `confirmDialog()` aus `src/lib/stores/dialog.js` und erhalten eine Promise (`null` bei Abbruch, sonst `{ option }` mit dem Zustand der optionalen Checkbox).

---

## Rechte-Konzept

Taurigon ist auf minimale Rechte ausgelegt:

| Operation | Root nötig? | Lösung |
|---|---|---|
| Container starten/stoppen | ❌ | Rootless Podman/Docker |
| `.localhost`-Auflösung | ❌ | `systemd-resolved` |
| Proxy-Ports (8080, später 8443) | ❌ | High-Ports (> 1024), nur an `127.0.0.1` gebunden |
| SSL-Zertifikate (geplant) | ❌ | mkcert (User-Trust-Store) |
| Datenpersistenz | ❌ | User-Volumes unter `~/.local/share` |

Der einzige potenzielle Root-Schritt ist die **einmalige Installation** der Container-Engine und Tauri-System-Dependencies – das ist normale Software-Installation, keine Laufzeit-Anforderung.
