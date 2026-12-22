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

**Entscheidung:** Ein zentraler Nginx-Container routet alle Projekt-Domains über einen einzigen Port für HTTP (Standard 8080 → Container 80) und einen für HTTPS (Standard 8443 → Container 443); beide anpassbar – siehe [Anpassbare Ports](#8-anpassbare-ports).

**Begründung:** Statt jedem Projekt einen eigenen Port zu geben, genügt ein Eingang. Neue Projekte = neue vHost-Config + Reload, kein neuer Port.

### 4a. HTTPS mit eigener lokaler CA, ein Zertifikat pro Projekt

**Entscheidung:** Taurigon erzeugt mit [rcgen](https://github.com/rustls/rcgen) selbst eine lokale CA (`ssl/ca.rs`) und signiert damit pro Projekt ein Zertifikat für `<name>.localhost` (`ssl/mod.rs`). Ein Wildcard-Zertifikat wird bewusst nicht genutzt, weil Browser `*.localhost` (Wildcard direkt unter einer Top-Level-Domain) ablehnen.

- **CA:** ECDSA P-256, 10 Jahre, `pathlen 0`, unter `~/.local/share/taurigon/ca/` (`0700`, Schlüssel `0600`), nie in einen Container gemountet. Name Constraints erlauben nur DNS `localhost` und schließen alle IP-Adressen aus. Sie entsteht beim ersten Bedarf; eine unvollständige oder defekte CA wird gemeldet und nicht überschrieben.
- **Projekt-Zertifikate:** 825 Tage, unter `~/.local/share/taurigon/certs/` als `<name>.crt.pem` und `<name>.key.pem` (Ordner `0700`, Schlüssel `0600`).
- **Erneuern:** Beim Schreiben der vHosts wird ein Zertifikat neu ausgestellt, wenn es älter als die CA-Datei (z. B. noch von mkcert) oder älter als 700 Tage ist (nach Änderungszeit der Datei).
- Ob ein Projekt HTTPS hat (`https` im Projekt-DTO), ergibt sich allein aus dem Vorhandensein beider Dateien – es gibt dafür keine Spalte in der Datenbank.
- Beim Anlegen eines Projekts wird das Zertifikat automatisch erzeugt. HTTPS lässt sich pro Projekt ein- und ausschalten (`cmd_project_enable_https`, `cmd_project_disable_https`). Beim Deaktivieren und beim Löschen des Projekts werden die Dateien entfernt.
- Der Zertifikatsordner wird read-only nach `/etc/nginx/certs` in den Proxy gemountet (`PROXY_CERTS_DIR` in `web/catalog.rs`; bei SELinux `:ro,Z`). Ein Projekt mit Zertifikat bekommt im vHost zusätzlich `listen 443 ssl`; HTTP bleibt erreichbar, es gibt **keine** Weiterleitung auf HTTPS.
- Der Default-vHost lauscht auch auf 443 mit `ssl_reject_handshake on`: Für unbekannte Domains bricht der TLS-Handshake ab, statt ein fremdes Zertifikat auszuliefern.
- Proxy-Container aus älteren Versionen ohne Port-443-Mapping werden beim Start, Neustart, Reload und beim Ein-/Ausschalten von HTTPS automatisch neu erzeugt (nur mit Label `taurigon=true`, siehe [Abschnitt 9](#9-serialisierte-container-aktionen-nur-eigene-container)).

**Vertrauen unter Linux** (`ssl/trust.rs`), einmalig unter Einstellungen → „HTTPS / SSL“:

- **Systemspeicher:** Der Button öffnet das Terminal-Dock mit `sudo trust anchor …` (Fedora, Arch) bzw. `update-ca-certificates` (Debian). Taurigon ruft selbst kein `sudo` auf. Geprüft wird ohne Root, ob die CA im System-Bundle steht.
- **NSS (Chrome/Firefox):** `cmd_install_nss_ca` trägt die CA per `certutil` ohne Root in `~/.pki/nssdb` und die Firefox-Profile ein. Flatpak-/Snap-Browser werden nicht erreicht.

**Windows-Zertifikatsspeicher unter WSL** (`ssl/windows_ca.rs`): Unter WSL läuft der Browser meist unter Windows, die Linux-Einträge erreichen ihn aber nicht. Ist die CA vorhanden, liefert `cmd_ssl_status` deshalb zusätzlich:

- `is_wsl` – läuft die App unter WSL?
- `windows_ca_command` – nur Anzeigetext zum manuellen Kopieren: `certutil.exe -user -addstore Root '<Pfad>'`. Enthält der Windows-Pfad `'`, Steuerzeichen oder Nicht-ASCII, gibt es keinen Text (`null`). Taurigon führt diesen Text nie über eine Shell aus.
- `windows_ca_installed` – `true`/`false`, `null` = nicht prüfbar (z. B. WSL-Interop aus, Timeout). Geprüft wird per `certutil.exe -user -verifystore Root <SHA-1-Thumbprint>` (Exit 0 = eingetragen, 5 s Timeout). Den Thumbprint (SHA-1 der DER-Bytes) berechnet Taurigon selbst, ohne zusätzliche Crate oder Prozess; SHA-1 dient hier nur als Kennung, so adressiert Windows das Zertifikat. Das Ergebnis wird je Thumbprint zwischengespeichert: „eingetragen“ dauerhaft, sonst 60 s. `refresh: true` („Status erneut prüfen“) und das Eintragen prüfen neu.
- `windows_ca_blocked_reason` – warum die CA nicht eingetragen werden darf (siehe „Vertrauensprüfung“); sonst `null`.
- `ca_thumbprint` – SHA-1-Thumbprint in Großbuchstaben, in Gruppen zu acht Zeichen (z. B. `CFDD34AB 5CF1A3F5 …`), zum Vergleich mit dem Windows-Dialog.

**Eintragen:** In „HTTPS / SSL“ erscheint der Unterabschnitt „Windows-Zertifikatsspeicher“ mit Status, Thumbprint und dem Button „CA in Windows eintragen“. Er ruft `cmd_install_windows_ca()` auf (liefert den neu geprüften SSL-Status). Das Backend führt `certutil.exe -user -addstore Root <Pfad>` direkt per Argumentliste aus – ohne Shell und ohne Terminal-Dock, mit 120 s Timeout (`INSTALL_TIMEOUT`). Grund: Shells wie fish und tcsh werten `\\` bzw. `!` auch in einfachen Anführungszeichen aus, ein Windows-Pfad (`\\wsl.localhost\…`) hätte den Befehl verfälscht. `-user` schreibt in den Store des Windows-Benutzers und braucht keine Admin-Rechte. Windows zeigt einen Bestätigungsdialog; der Nutzer vergleicht den Thumbprint und bestätigt mit „Ja“. Danach muss der Browser komplett neu gestartet werden. Abbruch, Timeout oder ein Startfehler (inkl. WSL-Interop, siehe [Abschnitt 10](#10-urls-und-ordner-öffnen-über-xdg-open)) ergeben eine verständliche Meldung.

- **certutil-Pfad:** `certutil.exe` wird über einen absoluten Pfad aufgerufen, nicht über den `PATH`: `wslpath -u 'C:\Windows\System32\certutil.exe'`, Fallback `/mnt/c/Windows/System32/certutil.exe`. Das funktioniert auch mit `appendWindowsPath=false`.
- **Vertrauensprüfung:** Der CA-Ordner wird vor dem Aufruf von `wslpath -w` kanonisiert. Das CA-Verzeichnis und `rootCA.pem` müssen dem eigenen Benutzer gehören und dürfen nicht für Gruppe oder andere beschreibbar sein (`trust_problem`). Sonst setzt der Status `windows_ca_blocked_reason`, es gibt keinen `windows_ca_command`, der Button wird ausgeblendet und `cmd_install_windows_ca` lehnt ab – ein anderer Benutzer soll keine eigene CA unterschieben können.
- **Prozesse:** `wslpath` und `certutil.exe` laufen über `run_captured` in `system/process.rs` (ohne Shell, mit Timeout, stdout per Drain-Thread).

> **Achtung:** Wer `rootCA-key.pem` (privater Schlüssel der CA) lesen kann, kann für alle Browser, die der CA vertrauen, gültige Zertifikate ausstellen – unter WSL nach dem Eintragen auch für die Windows-Browser. Die Datei nie teilen oder in ein Repository legen.

**Einschränkung:** Browser mit eigenem Zertifikatsspeicher außerhalb der genannten (Flatpak, Snap) prüft Taurigon nicht.

**Begründung:** Eine eigene CA braucht kein externes Tool und muss nur einmal eingetragen werden – selbstsignierte Zertifikate pro Projekt müsste man jedes Mal neu bestätigen. Der Systemspeicher ist der einzige Schritt, der sudo braucht, und bleibt deshalb sichtbar in der Hand des Nutzers.

### 5. Feature-Detection statt Distro-Detection

**Entscheidung:** Systemeigenschaften werden über tatsächliche Fähigkeiten geprüft (z. B. SELinux via `/sys/fs/selinux/enforce`), nicht über die Distro.

**Begründung:** Robuster gegenüber untypischen Setups (z. B. SELinux auf Arch nachgerüstet). Das `:Z`-Volume-Flag wird nur gesetzt, wenn SELinux wirklich enforcing ist.

### 6. Ein PHP-FPM-Container je Projekt

**Entscheidung:** Jedes PHP-Projekt läuft in `taurigon-php<version>-<projekt>` und mountet nur sein eigenes Verzeichnis. Ohne Tools und eigene Zeilen nutzt es direkt das Basis-Image seiner PHP-Version, sonst ein Projekt-Image `localhost/taurigon-project:<name>-<Prüfsumme>` darauf (`web/php_env.rs`). Tools und Zeilen stehen in der Datenbank, nicht im Projektordner: Der wird von Nginx ausgeliefert, und ein fremdes Projekt soll keine Bauanweisungen mitbringen können.

**Begründung:** Projekte mit gleicher PHP-Version brauchen verschiedene Tools (z. B. Shopware und WordPress). Das kostet je Projekt etwas Arbeitsspeicher. Ein fehlgeschlagener Bau trifft nur das eigene Projekt (503-Seite), der Proxy und die übrigen Projekte starten.

**Schreibrechte:** Unter rootless Podman läuft der Container mit `--userns=keep-id:uid=82,gid=82`; `www-data` entspricht damit dem eigenen Benutzer und darf in das Projekt schreiben, ohne root zu sein. Docker und rootful Podman bleiben ohne diese Zuordnung.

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
| URL für „Im Browser öffnen“ | Allowlist: Schema `http://`/`https://` (kleingeschrieben); Host `localhost`, `*.localhost` (Labels `a-z0-9-`) oder `127.0.0.1`; Port optional, 1–65535; Pfad/Query/Fragment nur `[A-Za-z0-9._~/?#=&%-]`, `%` nur mit zwei Hex-Ziffern; kein `@`. Übergabe an `xdg-open` als einzelnes Argument ohne Shell | `system/open.rs` (`validate_url`), aufgerufen in `cmd_open_url` |
| CA für Windows (nur WSL) | CA-Ordner kanonisiert; Verzeichnis und `rootCA.pem` gehören dem eigenen Benutzer, nicht für Gruppe/andere beschreibbar; `certutil.exe` per absolutem Pfad und Argumentliste | `ssl/windows_ca.rs` (`trust_problem`, `certutil_path`, `addstore_args`) |
| Windows-Pfad im Anzeigetext `windows_ca_command` | nur druckbares ASCII, kein `'`; sonst kein Text | `ssl/windows_ca.rs` (`is_safe_windows_path`) |
| Host-Port (Dienste, `proxy`, `proxy_https`) | 1024–65535, keine Kollision mit anderen Taurigon-Diensten, frei auf `127.0.0.1` | `ports/mod.rs` (`validate_port`) |
| Projektname für Zertifikate | wie Projektname; landet in `<name>.crt.pem`/`<name>.key.pem` und als DNS-Name im Zertifikat | `ssl/mod.rs` (`create_cert`, `remove_cert`) |
| Startbefehl im Terminal-Dock | nur druckbares ASCII, eine Zeile; sonst wird nichts gesendet | `src/lib/stores/terminals.js` (`startupInput`) |
| Web-Komponente | `proxy` oder `php-<Projektname>` | `web/catalog.rs` (`WebComponent::from_id`) |
| PHP-Tools | nur bekannte Kennungen (`node`, `wpcli`, `dbclients`) | `web/php_env.rs` (`normalize_tools`) |
| Eigene Containerfile-Zeilen | höchstens 4000 Zeichen, keine Steuerzeichen, keine `FROM`-Zeile; wirken sonst wie ein eigenes Containerfile | `web/php_env.rs` (`normalize_extra`) |

Zusätzlich setzt `tauri.conf.json` eine Content-Security-Policy für das App-Fenster.

Fehlermeldungen von `run`/`create` zeigen Werte von Umgebungsvariablen nur maskiert (`-e KEY=***`, `redact_args` in `engine/mod.rs`), damit z. B. Datenbank-Passwörter nicht in der UI landen.

### 8. Anpassbare Ports

**Entscheidung:** Jeder Dienst hat einen Standard-Host-Port (`default_host_port` in `services/catalog.rs`: MariaDB 8306, PostgreSQL 8432, Redis 8379; Proxy `PROXY_HTTP_PORT` = 8080 und `PROXY_HTTPS_PORT` = 8443 in `web/catalog.rs`). Vom Nutzer geänderte Ports liegen als Override in der SQLite-Tabelle `port_overrides` (Schlüssel `mariadb`, `postgres`, `redis`, `proxy`, `proxy_https`). `EffectivePorts` in `ports/mod.rs` ist die einzige Quelle für den tatsächlich genutzten Port – für das Port-Mapping und für die Anzeige.

**Begründung:** Ist ein Standard-Port schon von einem anderen Programm belegt, muss der Nutzer ausweichen können. Podman/Docker können die Ports eines bestehenden Containers nicht ändern, deshalb läuft ein Wechsel so ab:

1. Port prüfen (`validate_port`, siehe Tabelle oben).
2. Container stoppen und entfernen – die Daten in den Volumes bleiben.
3. Override speichern.
4. Lief der Container vorher, wird er mit dem neuen Port neu erzeugt und gestartet (beim Proxy: der gesamte Web-Stack).

Scheitert Schritt 2 oder 3, bleibt der alte Port; ein vorher laufender Container wird mit dem alten Port wieder gestartet. Die Fehlermeldung nennt den Endzustand. Unabhängig davon wird vor **jedem** Start geprüft, ob der Port frei ist (`ensure_free`), damit statt der Engine-Meldung ein verständlicher Hinweis erscheint. Ebenso lehnt `EffectivePorts::ensure_no_conflict` vor dem Start doppelt vergebene Ports mit einer verständlichen Meldung ab – das kann z. B. nach einem Update passieren, wenn ein alter Override (etwa der HTTP-Proxy auf 8443) mit dem neuen Standard-HTTPS-Port kollidiert; Taurigon belegt dann nichts still um. Ungültige Zeilen in `port_overrides` werden beim Laden einzeln übersprungen; dann gilt der Standard.

### 9. Serialisierte Container-Aktionen, nur eigene Container

**Entscheidung:** Alle verändernden Container-Aktionen (Dienste starten/stoppen/neu starten/entfernen, Port-Wechsel, Web-Stack starten/stoppen/neu laden, Web-Komponente entfernen, Projekt löschen) halten für ihre gesamte Laufzeit eine gemeinsame Sperre (`AppState::lock_ops` in `state.rs`). Lesende Commands (Listen, Status) sperren nicht. Vor dem Entfernen eines Containers – auch beim Port-Wechsel – prüft das Backend per `ensure_managed` (`engine/mod.rs`), dass er das Label `taurigon=true` trägt.

**Begründung:** Ohne Sperre könnten z. B. zwei parallele Port-Wechsel denselben Port speichern oder ein „Web-Stack starten“ den Proxy mitten im Port-Wechsel mit dem alten Port neu anlegen. Die Label-Prüfung verhindert, dass ein fremder Container, der zufällig einen Taurigon-Namen trägt, gelöscht wird. Die Sperre ist nicht reentrant: Ein gesperrter Command darf keinen anderen gesperrten Command aufrufen.

### 10. URLs und Ordner öffnen über `xdg-open`

**Entscheidung:** „Öffnen“ (`cmd_open_url`) und „Ordner öffnen“ (`cmd_open_project_folder`) starten `xdg-open` ohne Shell, mit dem Ziel als einzigem Argument (`system/open.rs`). Unter WSL reichen die xdg-utils selbst an Windows weiter (Standardbrowser bzw. Explorer); Taurigon hat dafür keine eigene Logik. Der App-`PATH` bleibt dabei unverändert (bereinigt wird er nur für Engine-Aufrufe, `system/path.rs`).

- Taurigon wartet höchstens 5 Sekunden (`WAIT_TIMEOUT`) auf den Exit-Status. Endet `xdg-open` mit Fehler oder lässt sich nicht starten, erscheint eine verständliche Meldung, z. B. „Kein Browser gefunden – bitte einen Browser installieren oder die Umgebungsvariable BROWSER setzen.“ bzw. „Kein Dateimanager gefunden – …“, ergänzt um die (gekürzte) Fehlerausgabe oder den Exit-Code. Läuft `xdg-open` nach 5 Sekunden noch, gilt das als Erfolg; der Prozess wird im Hintergrund eingesammelt.
- stderr liest ein eigener Drain-Thread bis EOF (`drain` in `system/process.rs`). Das Warten hängt so nicht an einem Browser, der stderr erbt und offen hält, und die Pipe bleibt offen, solange er läuft (kein SIGPIPE).
- Nur Projekt-URLs werden geöffnet (Allowlist `validate_url`, siehe Tabelle in [Abschnitt 7](#7-nur-lokal-erreichbar-eingaben-per-allowlist)); den Ordnerpfad nimmt `cmd_open_project_folder` aus der Projektdatenbank, nicht vom Frontend.
- **WSL-Interop ausgefallen:** Fehlt unter WSL die binfmt-Registrierung (`/proc/sys/fs/binfmt_misc/WSLInterop` bzw. `WSLInterop-late`) oder enthält die Fehlerausgabe „Exec format error“, lautet die Meldung stattdessen: Windows-Programme können aus WSL gerade nicht gestartet werden; Abhilfe `sudo systemctl restart systemd-binfmt` oder in Windows `wsl --shutdown`.

**Begründung:** Vorher wurden Fehler still verschluckt – der Klick tat dann einfach nichts. `xdg-open` ist auf Linux-Desktops und unter WSL vorhanden und kennt den eingestellten Standardbrowser; Taurigon muss weder Browser noch Windows-Pfade selbst ermitteln.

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
    │   │   ├── php_env.rs        #   Tools und Image je Projekt
    │   │   └── vhost.rs          #   Nginx-vHost-Generator
    │   ├── ssl/                  # SSL-Zertifikate
    │   │   ├── mod.rs            #   CA-Status, Zertifikatsdateien, Erneuern
    │   │   ├── ca.rs             #   eigene lokale CA
    │   │   ├── trust.rs          #   Systemspeicher und NSS unter Linux
    │   │   └── windows_ca.rs     #   CA im Windows-Zertifikatsspeicher (nur WSL)
    │   ├── terminal/             # Integriertes Terminal
    │   │   └── mod.rs            #   TerminalManager (PTY)
    │   └── system/               # Umgebungserkennung
    │       ├── mod.rs
    │       ├── inspector.rs
    │       ├── path.rs           #   PATH-Suche, WSL-Erkennung, bereinigter Engine-PATH
    │       ├── process.rs        #   Hilfsprogramme mit Timeout, Drain-Thread für Ausgaben
    │       └── open.rs           #   URLs/Ordner öffnen per xdg-open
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
├── ca/                   # lokale CA (0700), rootCA-key.pem (0600)
├── certs/                # Projekt-Zertifikate (0700), read-only im Proxy
│   ├── <name>.crt.pem
│   └── <name>.key.pem    # privater Schlüssel (0600)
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

### Terminal-Dock mit Startbefehl

`openTerminal(title, cwd, { command })` in `src/lib/stores/terminals.js` öffnet einen neuen Tab im Terminal-Dock. Ein optionaler `command` wird nach dem Start der Shell einmal eingegeben (genutzt für „In Systemspeicher eintragen“ → `sudo trust anchor …`). Erlaubt ist nur eine Zeile aus druckbaren ASCII-Zeichen (`startupInput`); enthält der Befehl Zeilenumbrüche, Steuerzeichen, Escape-Sequenzen oder Nicht-ASCII, wird nichts gesendet.

### Dienste-Seite und Web-Stack

Die Dienste-Seite (`src/routes/services/+page.svelte`) zeigt neben MariaDB, PostgreSQL und Redis einen Bereich „Web-Stack“ mit Nginx-Proxy und einem PHP-FPM-Container je PHP-Projekt (`cmd_list_web_components`). Dort lässt sich der gesamte Web-Stack starten und stoppen, der HTTP- und HTTPS-Port des Proxys ändern (Nginx-Proxy-Zeile, `cmd_set_proxy_port` bzw. `cmd_set_proxy_https_port`) und jede Komponente einzeln entfernen (`cmd_remove_web_component`, mit Bestätigungsdialog). Konfigurations- und Projektdateien bleiben dabei erhalten; der nächste Start des Web-Stacks legt die Container wieder an. Die Projekte-Seite liest die Proxy-Ports per `cmd_proxy_port` und `cmd_proxy_https_port`; Projekte mit HTTPS zeigen und öffnen ihre `https://`-URL mit dem HTTPS-Port.

**PHP-Image:** Als Basis baut Taurigon je Version ein lokales Image aus `web/php.Containerfile` (offizielles `php:<v>-fpm-alpine` plus Erweiterungen und Composer). Der Tag `localhost/taurigon-php:<v>-<Prüfsumme>` ändert sich mit der Bauanleitung. Ein Container mit anderem Image wird erst nach erfolgreichem Bau ersetzt, fremde Container nie. phpredis wird mit fester Version und SHA-256 geladen; `composer:2` und die Alpine-Pakete sind nicht festgepinnt.

Die angebotenen PHP-Versionen pflegt allein das Backend in `web/catalog.rs` (`PHP_VERSION_INFOS` mit Ende des Security-Supports, `DEFAULT_PHP_VERSION`). Das Frontend lädt sie per `cmd_php_versions` (`version`, `is_default`, `deprecated`, `eol_date` = letzter Tag mit Sicherheitsupdates). „Veraltet“ heißt: Support endet in weniger als 90 Tagen oder ist vorbei. Die Hilfsfunktionen für Labels und Hinweise liegen in `src/lib/stores/php.js`. Eine neue PHP-Version erfordert nur einen Eintrag in `PHP_VERSION_INFOS`.

---

## Rechte-Konzept

Taurigon ist auf minimale Rechte ausgelegt:

| Operation | Root nötig? | Lösung |
|---|---|---|
| Container starten/stoppen | ❌ | Rootless Podman/Docker |
| `.localhost`-Auflösung | ❌ | `systemd-resolved` |
| Proxy- und Dienst-Ports (Standard 8080, 8443 usw.) | ❌ | High-Ports (≥ 1024, anpassbar), nur an `127.0.0.1` gebunden |
| SSL-Zertifikate pro Projekt | ❌ | im App-Prozess erzeugt, Dateien unter `~/.local/share/taurigon/certs/` |
| Lokale CA in die Linux-Trust-Stores | ⚠️ ggf. (System-Store) | einmalig, vom Nutzer im Terminal-Dock ausgeführt; Taurigon ruft kein sudo selbst auf |
| Lokale CA in den Windows-Zertifikatsspeicher (nur WSL) | ❌ (keine Windows-Admin-Rechte) | `cmd_install_windows_ca`: `certutil.exe -user -addstore Root <Pfad>` per Argumentliste ohne Shell, Store des Windows-Benutzers; Windows fragt per Dialog nach (Thumbprint vergleichen). Nur für eine CA, die dem eigenen Benutzer gehört und nicht für andere beschreibbar ist |
| URLs und Ordner öffnen | ❌ | `xdg-open` im User-Kontext (unter WSL weiter an Windows) |
| Datenpersistenz | ❌ | User-Volumes unter `~/.local/share` |

Die einzigen potenziellen Root-Schritte sind die **einmalige Installation** der Container-Engine, und der Tauri-System-Dependencies sowie das einmalige Eintragen der CA in den Systemspeicher – das ist normale Software-Installation bzw. Einrichtung, keine Laufzeit-Anforderung. Fällt unter WSL das Starten von Windows-Programmen aus (WSL-Interop), kann zusätzlich `sudo systemctl restart systemd-binfmt` nötig werden; alternativ genügt in Windows `wsl --shutdown` (siehe [Abschnitt 10](#10-urls-und-ordner-öffnen-über-xdg-open)).
