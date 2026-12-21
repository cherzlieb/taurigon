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
│  │ EffectivePorts   (Ports + Overrides)  │  │
│  └───────────────────────────────────────┘  │
│  State: SQLite + SystemInfo + Ops-Lock      │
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

**Entscheidung:** Ein zentraler Nginx-Container routet alle Projekt-Domains über einen einzigen Port (Standard 8080, anpassbar – siehe [Anpassbare Ports](#8-anpassbare-ports); 8443 für HTTPS ist mit mkcert geplant).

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
| PHP-Version | `8.2` … `8.6` | `web/catalog.rs` (`PHP_VERSION_INFOS` → `PHP_VERSIONS`) |
| DB-/Benutzername | `^[A-Za-z_][A-Za-z0-9_]{0,62}$` | `database/mod.rs` (`validate_ident`) |
| DB-Passwort | nicht leer, keine Steuerzeichen; wird escaped | `database/mod.rs` (`validate_password`) |
| URL für „Im Browser öffnen“ | nur `http://` / `https://` | `commands.rs` (`cmd_open_url`) |
| Host-Port | 1024–65535, keine Kollision mit anderen Taurigon-Diensten, frei auf `127.0.0.1` | `ports/mod.rs` (`validate_port`) |
| Web-Komponente | `proxy`, `php82` … `php86` (aus `PHP_VERSIONS` abgeleitet) | `web/catalog.rs` (`WebComponent::from_id`) |

Zusätzlich setzt `tauri.conf.json` eine Content-Security-Policy für das App-Fenster.

Fehlermeldungen von `run`/`create` zeigen Werte von Umgebungsvariablen nur maskiert (`-e KEY=***`, `redact_args` in `engine/mod.rs`), damit z. B. Datenbank-Passwörter nicht in der UI landen.

### 8. Anpassbare Ports

**Entscheidung:** Jeder Dienst hat einen Standard-Host-Port (`default_host_port` in `services/catalog.rs`: MariaDB 8306, PostgreSQL 8432, Redis 8379; Proxy `PROXY_HTTP_PORT` = 8080 in `web/catalog.rs`). Vom Nutzer geänderte Ports liegen als Override in der SQLite-Tabelle `port_overrides` (Schlüssel `mariadb`, `postgres`, `redis`, `proxy`). `EffectivePorts` in `ports/mod.rs` ist die einzige Quelle für den tatsächlich genutzten Port – für das Port-Mapping und für die Anzeige.

**Begründung:** Ist ein Standard-Port schon von einem anderen Programm belegt, muss der Nutzer ausweichen können. Podman/Docker können die Ports eines bestehenden Containers nicht ändern, deshalb läuft ein Wechsel so ab:

1. Port prüfen (`validate_port`, siehe Tabelle oben).
2. Container stoppen und entfernen – die Daten in den Volumes bleiben.
3. Override speichern.
4. Lief der Container vorher, wird er mit dem neuen Port neu erzeugt und gestartet (beim Proxy: der gesamte Web-Stack).

Scheitert Schritt 2 oder 3, bleibt der alte Port; ein vorher laufender Container wird mit dem alten Port wieder gestartet. Die Fehlermeldung nennt den Endzustand. Unabhängig davon wird vor **jedem** Start geprüft, ob der Port frei ist (`ensure_free`), damit statt der Engine-Meldung ein verständlicher Hinweis erscheint. Ungültige Zeilen in `port_overrides` werden beim Laden einzeln übersprungen; dann gilt der Standard.

### 9. Serialisierte Container-Aktionen, nur eigene Container

**Entscheidung:** Alle verändernden Container-Aktionen (Dienste starten/stoppen/neu starten/entfernen, Port-Wechsel, Web-Stack starten/stoppen/neu laden, Web-Komponente entfernen, Projekt löschen) halten für ihre gesamte Laufzeit eine gemeinsame Sperre (`AppState::lock_ops` in `state.rs`). Lesende Commands (Listen, Status) sperren nicht. Vor dem Entfernen eines Containers – auch beim Port-Wechsel – prüft das Backend per `ensure_managed` (`engine/mod.rs`), dass er das Label `taurigon=true` trägt.

**Begründung:** Ohne Sperre könnten z. B. zwei parallele Port-Wechsel denselben Port speichern oder ein „Web-Stack starten“ den Proxy mitten im Port-Wechsel mit dem alten Port neu anlegen. Die Label-Prüfung verhindert, dass ein fremder Container, der zufällig einen Taurigon-Namen trägt, gelöscht wird. Die Sperre ist nicht reentrant: Ein gesperrter Command darf keinen anderen gesperrten Command aufrufen.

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
    │   ├── state.rs              # Globaler App-State (DB + SystemInfo + Ops-Lock)
    │   ├── db/                   # SQLite-Zugang & Migrationen (projects, port_overrides)
    │   ├── ports/                # Port-Verwaltung
    │   │   └── mod.rs            #   EffectivePorts, Overrides, Port-Prüfung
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
    │   │   ├── catalog.rs        #   Images, Standard-Ports, PHP-Versionen, Komponenten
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
├── taurigon.db           # SQLite: Projekt-Metadaten, Port-Overrides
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

`PortEditor.svelte` zeigt den Port eines Dienstes und öffnet per Stift-Button ein Zahlenfeld (Enter speichert, Escape bricht ab). Die Vorprüfung im Frontend (`parsePort` in `src/lib/stores/port.js`, ganze Zahl 1024–65535) ist nur grob; ob der Port frei ist und nicht mit einem anderen Dienst kollidiert, entscheidet das Backend. Dessen Fehlermeldung erscheint direkt unter dem Feld.

### Dienste-Seite und Web-Stack

Die Dienste-Seite (`src/routes/services/+page.svelte`) zeigt neben MariaDB, PostgreSQL und Redis einen Bereich „Web-Stack“ mit Nginx-Proxy und allen PHP-FPM-Versionen (`cmd_list_web_components`). Dort lässt sich der gesamte Web-Stack starten und stoppen, der Proxy-Port ändern und jede Komponente einzeln entfernen (`cmd_remove_web_component`, mit Bestätigungsdialog). Konfigurations- und Projektdateien bleiben dabei erhalten; der nächste Start des Web-Stacks legt die Container wieder an. Die Projekte-Seite liest den Proxy-Port per `cmd_proxy_port` und zeigt ihn an.

Die angebotenen PHP-Versionen pflegt allein das Backend in `web/catalog.rs` (`PHP_VERSION_INFOS` mit Ende des Security-Supports, `DEFAULT_PHP_VERSION`). Das Frontend lädt sie per `cmd_php_versions` (`version`, `is_default`, `deprecated`, `eol_date` = letzter Tag mit Sicherheitsupdates). „Veraltet“ heißt: Support endet in weniger als 90 Tagen oder ist vorbei. Die Hilfsfunktionen für Labels und Hinweise liegen in `src/lib/stores/php.js`. Eine neue PHP-Version erfordert nur einen Eintrag in `PHP_VERSION_INFOS`.

---

## Rechte-Konzept

Taurigon ist auf minimale Rechte ausgelegt:

| Operation | Root nötig? | Lösung |
|---|---|---|
| Container starten/stoppen | ❌ | Rootless Podman/Docker |
| `.localhost`-Auflösung | ❌ | `systemd-resolved` |
| Proxy- und Dienst-Ports (Standard 8080 usw., später 8443) | ❌ | High-Ports (≥ 1024, anpassbar), nur an `127.0.0.1` gebunden |
| SSL-Zertifikate (geplant) | ❌ | mkcert (User-Trust-Store) |
| Datenpersistenz | ❌ | User-Volumes unter `~/.local/share` |

Der einzige potenzielle Root-Schritt ist die **einmalige Installation** der Container-Engine und Tauri-System-Dependencies – das ist normale Software-Installation, keine Laufzeit-Anforderung.
