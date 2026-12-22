# 📄 CHANGELOG.md

Alle nennenswerten Änderungen an diesem Projekt werden hier dokumentiert.

Format orientiert an [Keep a Changelog](https://keepachangelog.com/de/1.1.0/),
Versionierung nach [SemVer](https://semver.org/lang/de/).

---

## [Unreleased]

---

## [0.10.0] – 2026-12-22

### Behoben

- Ein Projekt anzulegen oder seine PHP-Version zu ändern, startet nicht mehr
  alle gestoppten Projekte

### Hinzugefügt

- Einstellungen: ganz unten Version von Taurigon und Link zum Repository
- Live-Anzeige beim Image-Download und -Bauen: aktueller Vorgang, letzte
  Ausgabezeile und beim Bauen „Schritt x von y“

### Geändert

- Fehlermeldungen beim Image-Bauen enthalten auch die normale Ausgabe des
  Builds; beim Download nur noch die letzten 50 Zeilen

---

## [0.9.0] – 2026-12-22

### Hinzugefügt

- Projekte-Seite: „Container“ öffnet ein Terminal im PHP-Container des
  Projekts, z. B. für `composer require`
- Projekte-Seite: Ein Globus vor dem Projektnamen ist grün, wenn die Seite
  läuft; die Domain steht neben dem Namen

### Geändert

- Projekte-Seite: HTTPS wird über die Anzeige `http`/`https` links von der PHP-Version
  umgeschaltet statt über ein Schloss rechts
- Projekte-Seite: Der Knopf für ein Terminal auf dem Host entfällt; bei
  PHP-Projekten öffnet „Container“ ein Terminal

---

## [0.8.0] – 2026-12-22

### Hinzugefügt

- Projekte-Seite: Dialog „PHP-Umgebung“ je Projekt mit Tools (Node.js + npm,
  WP-CLI, Datenbank-Clients) und eigenen Containerfile-Zeilen

### Geändert

- Jedes PHP-Projekt läuft in einem eigenen Container
  (`taurigon-php<version>-<projekt>`), der nur seinen Projektordner sieht. Die bisher
  geteilten Container `taurigon-php82` bis `taurigon-php86` werden beim
  nächsten Start des Webservers entfernt
- Unter rootless Podman läuft PHP mit deiner Benutzerkennung und kann in den
  Projektordner schreiben

---

## [0.7.0] – 2026-12-22

### Hinzugefügt

- PHP-Container mit Erweiterungen (pdo_mysql, mysqli, pdo_pgsql, pgsql,
  redis, mbstring, intl, gd, zip, bcmath, exif, pcntl) und Composer. Das
  Image wird beim ersten Start einer PHP-Version lokal gebaut (dauert etwa
  ein bis zwei Minuten); vorhandene PHP-Container werden dabei ersetzt.
  PHP 8.6 nutzt die Vorabversion 6.4.0RC3 von phpredis

---

## [0.6.1] – 2026-12-22

### Hinzugefügt

- `LICENSE`-Datei (MIT)

### Geändert

- Roadmap neu geordnet: erst Alltagstauglichkeit und Politur, dann
  Templates, dann Release

---

## [0.6.0] – 2026-12-22

### Geändert

- **HTTPS ohne mkcert:** Taurigon erzeugt eine eigene lokale CA (auf
  `.localhost` beschränkt) und signiert die Projekt-Zertifikate selbst.
  Vorhandene Zertifikate werden beim nächsten Start bzw. Neuladen des
  Web-Stacks neu ausgestellt
- Die CA lässt sich aus den Einstellungen in den Systemspeicher (Terminal,
  sudo) und in die NSS-Datenbanken für Chrome/Firefox eintragen; neuer
  Command `cmd_install_nss_ca`
- Standard-PHP-Version für neue Projekte ist jetzt 8.6 (bisher 8.5).
  Vorhandene Projekte behalten ihre Version
- Einstellungen: kopierbare Werte sehen einheitlich aus und werden nicht mehr
  abgeschnitten; Tastenkombinationen erscheinen als Tastenkappen

### Upgrade-Hinweis

- Die neue CA einmal eintragen (unter WSL in Windows). Die alte mkcert-CA
  bleibt vertraut, bis man sie selbst entfernt (`mkcert -uninstall`, unter
  Windows über `certmgr.msc`)

---

## [0.5.0] – 2026-12-21

### Hinzugefügt

- **HTTPS via mkcert:** Pro Projekt ein lokal vertrauenswürdiges Zertifikat
  für `<name>.localhost` (bewusst kein Wildcard – Browser lehnen
  `*.localhost` ab). Abgelegt unter `~/.local/share/taurigon/certs/` als
  `<name>.crt.pem` und `<name>.key.pem` (Ordner `0700`, Schlüssel `0600`).
  Beim Anlegen eines Projekts wird das Zertifikat automatisch erzeugt, wenn
  mkcert vorhanden und die CA installiert ist; sonst lässt sich HTTPS auf
  der Projekte-Seite pro Projekt ein- und ausschalten. Beim Deaktivieren und
  beim Löschen des Projekts werden die Dateien entfernt
- Neuer Bereich „HTTPS / SSL“ in den Einstellungen: zeigt, ob mkcert
  gefunden wurde (Suche im `PATH`, Aufruf ohne Shell) und ob die lokale CA
  installiert ist. „CA installieren“ öffnet einen Tab im Terminal-Dock und
  führt dort `mkcert -install` aus (eine sudo-Abfrage ist dort sichtbar).
  Fehlt mkcert, stehen Installationsbefehle für Debian/Ubuntu, Fedora und
  Arch zum Kopieren bereit
- **Windows-Zertifikatsspeicher unter WSL:** Läuft Taurigon unter WSL, steht
  der Browser meist unter Windows, und `mkcert -install` erreicht nur die
  Linux-Trust-Stores. Unter „HTTPS / SSL“ gibt es dann den Unterabschnitt
  „Windows-Zertifikatsspeicher“ mit Status, dem SHA-1-Thumbprint der CA und
  dem Button „CA in Windows eintragen“ (`ssl/windows_ca.rs`)
- Neuer Command `cmd_install_windows_ca()` → SSL-Status: führt
  `certutil.exe -user -addstore Root <Pfad>` direkt per Argumentliste aus –
  ohne Shell, ohne Terminal-Dock, mit 120 s Timeout (Store des
  Windows-Benutzers, keine Admin-Rechte). Windows zeigt dabei einen
  Bestätigungsdialog; den Thumbprint dort mit dem in Taurigon angezeigten
  vergleichen und mit „Ja“ bestätigen, danach den Browser komplett neu
  starten
- `cmd_ssl_status({ refresh? })` liefert zusätzlich `is_wsl`,
  `windows_ca_command` (nur noch Anzeigetext zum manuellen Kopieren),
  `windows_ca_installed` (`true`/`false`, `null` = nicht prüfbar),
  `windows_ca_blocked_reason` und `ca_thumbprint` (SHA-1, Großbuchstaben, in
  Gruppen zu acht Zeichen wie im Windows-Dialog). Geprüft wird per
  `certutil.exe -user -verifystore Root <SHA-1-Thumbprint>` (5 s Timeout);
  das Ergebnis wird zwischengespeichert – „installiert“ dauerhaft, sonst
  60 s. `refresh: true` („Status erneut prüfen“) und das Eintragen prüfen neu
- Neues Modul `system/process.rs`: Hilfsprogramme (`wslpath`,
  `certutil.exe`, `xdg-open`) ohne Shell und mit Timeout starten; Ausgaben
  liest ein eigener Drain-Thread
- **Skalierung per Schnellwahl:** In den Einstellungen unter „Fenster“ gibt es
  Klein (100 %), Mittel (125 %), Groß (150 %) und „Eigene“. Unter „Eigene“
  wird der Wert direkt in ganzen Prozent eingegeben (100–250 %); der
  bisherige Schieberegler entfällt. `UI_SCALE_PRESETS` in
  `src/lib/stores/preferences.js`
- **HTTPS-Port des Proxys:** zusätzlicher Host-Port, Standard 8443 →
  Container-Port 443, nur an `127.0.0.1` gebunden. Anpassbar auf der
  Dienste-Seite in der Nginx-Proxy-Zeile (gleiche Prüfung wie die übrigen
  Ports, Override-Schlüssel `proxy_https` in `port_overrides`)
- Die Projekte-Seite zeigt bei Projekten mit HTTPS die `https://`-URL mit
  dem HTTPS-Port und öffnet sie im Browser
- Neue Commands `cmd_ssl_status`, `cmd_project_enable_https`,
  `cmd_project_disable_https`, `cmd_proxy_https_port` und
  `cmd_set_proxy_https_port`; Projekte enthalten das Feld `https` (ergibt
  sich aus den vorhandenen Zertifikatsdateien)
- `openTerminal(title, cwd, { command })` kann einen einmaligen Startbefehl
  ins neue Terminal geben (nur eine Zeile aus druckbarem ASCII)
- Frontend-Tests `ssl.test.js` und `ssl.invoke.test.js` (letzterer prüft die
  Tauri-Aufrufe über einen Stub für `window.__TAURI_INTERNALS__.invoke`)

### Geändert

- Der Proxy-Container bindet den Zertifikatsordner read-only nach
  `/etc/nginx/certs` ein (bei SELinux `:ro,Z`). Projekte mit Zertifikat
  lauschen zusätzlich auf 443; HTTP bleibt ohne Weiterleitung erreichbar
- Proxy-Container aus älteren Versionen ohne Port-443-Mapping werden beim
  Start, Neustart, Reload und beim Ein-/Ausschalten von HTTPS automatisch neu
  erzeugt (nur Container mit Label `taurigon=true`)
- Die Skalierung der Oberfläche beträgt mindestens 100 % (vorher 50 %) und
  ist nicht mehr an 25-%-Schritte gebunden; gespeicherte Werte unter 100 %
  werden beim Laden auf 100 % angehoben

### Sicherheit

- Der Default-vHost lauscht auch auf 443 mit `ssl_reject_handshake on`:
  Für unbekannte Domains bricht der TLS-Handshake ab, statt das Zertifikat
  eines anderen Projekts auszuliefern
- `cmd_open_url` öffnet nur noch lokale Projekt-URLs (Allowlist,
  `validate_url` in `system/open.rs`): Schema `http`/`https`, Host
  `localhost`, `*.localhost` oder `127.0.0.1`, optional Port 1–65535; Pfad,
  Query und Fragment nur aus `[A-Za-z0-9._~/?#=&%-]`, `%` nur mit zwei
  Hex-Ziffern; kein `@`. Geöffnet wird ohne Shell mit der URL als einzelnem
  Argument
- Die Windows-CA wird nicht mehr per Terminal-Dock eingetragen, sondern per
  Argumentliste ohne Shell: Shells wie fish und tcsh werten `\\` bzw. `!`
  auch in einfachen Anführungszeichen aus, ein Windows-Pfad hätte den Befehl
  verfälschen können
- `certutil.exe` wird über einen absoluten Pfad aufgerufen
  (`wslpath -u 'C:\Windows\System32\certutil.exe'`, Fallback
  `/mnt/c/Windows/System32/certutil.exe`), nicht über den `PATH`
- Eingetragen wird die CA nur, wenn das CAROOT-Verzeichnis und `rootCA.pem`
  dem eigenen Benutzer gehören und nicht für Gruppe oder andere beschreibbar
  sind; sonst nennt `windows_ca_blocked_reason` den Grund und der Button
  entfällt. CAROOT wird vor dem Aufruf von `wslpath` kanonisiert

### Behoben

- **„Öffnen“ und „Ordner öffnen“:** Fehler wurden vorher still verschluckt –
  der Klick tat dann einfach nichts. Beide laufen jetzt über `xdg-open`
  (`system/open.rs`), das unter WSL selbst an Windows weiterreicht
  (Standardbrowser bzw. Explorer). Taurigon wartet bis zu 5 Sekunden auf
  dessen Exit-Status; ein Fehler erscheint als verständliche Meldung (z. B.
  „Kein Browser gefunden – … oder die Umgebungsvariable BROWSER setzen.“).
  Läuft `xdg-open` nach 5 Sekunden noch, gilt das als Erfolg. stderr liest
  ein eigener Drain-Thread (`system/process.rs`): Das Öffnen hängt nicht an
  einem Browser, der stderr erbt, und es gibt kein SIGPIPE
- Ist unter WSL das Starten von Windows-Programmen ausgefallen (binfmt-
  Eintrag `WSLInterop` bzw. `WSLInterop-late` fehlt oder „Exec format
  error“), nennt die Meldung die Abhilfe: `sudo systemctl restart
  systemd-binfmt` oder in Windows `wsl --shutdown`
- Doppelt vergebene Ports (z. B. ein alter Override auf 8443, der nun mit
  dem HTTPS-Port kollidiert) werden vor dem Start mit verständlicher Meldung
  abgelehnt (`EffectivePorts::ensure_no_conflict`), statt still umbelegt zu
  werden oder an der Engine zu scheitern

### Hinweis

„CA installiert“ bedeutet nur, dass `rootCA.pem` im Verzeichnis von
`mkcert -CAROOT` liegt. Ob die CA wirklich im System- oder Browser-Trust-Store
eingetragen ist, prüft Taurigon nicht. Zeigt der Browser trotz „Bereit“ eine
Warnung, `mkcert -install` erneut ausführen. Ausnahme WSL: Dort prüft
Taurigon zusätzlich den Windows-Zertifikatsspeicher des Benutzers per
`certutil.exe`; warnt der Browser trotz „In Windows eingetragen“, ihn
vollständig neu starten (alle Fenster schließen).

Wer `rootCA-key.pem` (im CAROOT) lesen kann, kann Zertifikate ausstellen,
denen jeder Browser mit dieser CA vertraut – unter WSL nach dem Eintragen
auch die Windows-Browser. Die Datei deshalb nie teilen.

---

## [0.4.0] – 2026-12-21

### Hinzugefügt

- Terminal-Dock am unteren Rand mit Tabs: mehrere Sitzungen parallel, bleibt
  beim Seitenwechsel bestehen, ein-/ausklappbar, Höhe per Ziehen änderbar;
  „+“ öffnet ein Terminal im Home-Verzeichnis. Strg+Umschalt+C/V kopiert/fügt
  ein; nach Prozessende lässt sich die Shell per „Neu starten“ erneut starten.
- Erweiterte Einstellungen: Projekt-Standards (Typ, PHP-Version), Terminal
  (Shell, Schriftgröße, Farbschema), Verhalten (Dienste/Webserver beim Start
  starten, Status im Hintergrund aktualisieren), System & Engine (Anzeige von
  Engine, Modus, Distribution, SELinux und Speicherorten; bevorzugte Engine
  Podman/Docker) sowie „Auf Standard zurücksetzen“.
- Fenster-Einstellungen: Modus (Fenster, Maximiert, Vollbild), Fenstergröße
  (gängige Größen von 1280 × 720 bis 2560 × 1440 oder benutzerdefiniert, mindestens 1280 × 720),
  Skalierung der gesamten Oberfläche (50–250 % in 25-%-Schritten),
  Titelleiste des Systems oder eigene mit Minimieren/Maximieren/Schließen
  (auch im Vollbild sichtbar); F11 schaltet Vollbild vorübergehend um.
- Neue Tabelle `settings` in der SQLite-Datenbank (aktuell für die Engine-Wahl).

### Behoben

- Terminal-Farbschema (hell/dunkel) wurde nicht angezeigt: xterm färbte den
  Viewport per CSS fest schwarz.

### Geändert

- Das Terminal-Farbschema gilt auch für die Log-Ansichten (Logs-Reiter und
  Log-Dialog der Dienste).
- Standard-Fenstergröße ist 1920 × 1080.
- Schnellerer Start: xterm wird erst beim ersten Terminal geladen, und die
  Fenster-Einstellungen lösen bei Standardwerten keine Fensteraufrufe mehr aus.
- `cmd_terminal_open` akzeptiert eine Shell (nur aus der Liste der auf dem
  System vorhandenen Shells) und startet bei leerem Verzeichnis im
  Home-Verzeichnis. Das Terminal-Panel der Projekte-Seite entfällt zugunsten
  des Docks.

---

## [0.3.0] – 2026-12-21

### Hinzugefügt

- Eigener Bestätigungsdialog (`ConfirmDialog.svelte`, Store `dialog.js` mit
  Promise-API `confirmDialog()`); per Tastatur bedienbar (Fokus startet auf
  „Abbrechen“, Escape bricht ab, Fokus bleibt im Dialog); Schutz gegen
  versehentliches Bestätigen per Doppelklick auf den Auslöser
- Erste Frontend-Tests (`src/lib/stores/dialog.test.js`, ohne Zusatzpaket);
  `bun run check` führt sie per `bun test` mit aus
- **Ports anpassbar:** Der Host-Port von MariaDB, PostgreSQL, Redis und dem
  Nginx-Proxy lässt sich auf der Dienste-Seite direkt am Dienst ändern
  (`PortEditor.svelte`). Erlaubt sind 1024–65535; der Port darf nicht von
  einem anderen Taurigon-Dienst genutzt werden und muss auf `127.0.0.1` frei
  sein. Gespeichert wird in der neuen SQLite-Tabelle `port_overrides`; ohne
  Eintrag gelten die Standardports (8306, 8432, 8379, Proxy 8080)
- Beim Port-Wechsel wird der Container neu erzeugt (Daten in den Volumes
  bleiben erhalten) und, falls er vorher lief, wieder gestartet. Schlägt der
  Wechsel fehl, bleibt der alte Port; die Meldung nennt den Endzustand
- **Web-Stack auf der Dienste-Seite:** Nginx-Proxy und PHP-FPM 8.2–8.6
  mit Status und Proxy-Port; der gesamte Web-Stack lässt sich dort starten
  und stoppen, einzelne Komponenten lassen sich entfernen (Konfiguration und
  Projektdateien bleiben erhalten)
- Neue Commands `cmd_set_service_port`, `cmd_set_proxy_port`,
  `cmd_list_web_components` und `cmd_remove_web_component`
- Frontend-Tests für die Port-Eingabe (`src/lib/stores/port.test.js`)
- **PHP 8.5 und 8.6:** neue PHP-FPM-Versionen; 8.5 ist Standard für neue
  Projekte. Die Versionsliste kommt aus einer einzigen Quelle im Backend
  (`web/catalog.rs`, Command `cmd_php_versions`) inklusive Ende des
  Security-Supports. Versionen, deren Support in weniger als 90 Tagen
  endet, gelten als veraltet (aktuell 8.2, EOL 31.12.2026): Die Auswahl
  kennzeichnet sie, das Formular zeigt einen Hinweis, und Projekte erhalten
  ein Badge „veraltet“ bzw. „nicht unterstützt“, wenn ihre Version nicht
  mehr angeboten wird
- **Web-Stack einzeln steuerbar:** Nginx-Proxy und jede PHP-FPM-Version lassen
  sich auf der Dienste-Seite einzeln starten, stoppen und neu starten (Commands
  `cmd_start_web_component`, `cmd_stop_web_component`,
  `cmd_restart_web_component`). Je Komponente werden Image und Anzahl der
  nutzenden Projekte angezeigt; unbenutzte, nicht erstellte PHP-Versionen
  stehen eingeklappt unter „Weitere PHP-Versionen“
- **Logs:** Die letzten 200 Zeilen jedes Dienst- und Web-Containers lassen
  sich in einem Dialog ansehen (Command `cmd_container_logs`, stdout und
  stderr zeitlich zusammengeführt, nur für Taurigon-Container)
- **Zugangsdaten kopieren:** Dienst-Karten zeigen Host, Port, Benutzer,
  Passwort und Verbindungs-URL mit Kopieren-Button; „Alle starten/stoppen“
  für die Datendienste
- **Datenbanken je Engine:** „Neue Datenbank“ steht jetzt im jeweiligen
  Abschnitt (MariaDB/PostgreSQL) und klappt eine Eingabezeile auf; bei
  gestopptem Dienst gibt es direkt „Dienst starten“. Dazu: Verbindungs-URL
  kopieren, Passwort-Generator und Anzeigen-Umschalter im Benutzer-Dialog,
  Ladezustand und Fehler je Engine
- **Projekte:** kompakter Webserver-Status im Seitenkopf, einklappbares
  Formular „Neues Projekt“, Suche (ab 4 Projekten), PHP-Version eines
  Projekts nachträglich ändern (`cmd_update_project_php`), Projektordner
  öffnen (`cmd_open_project_folder`), Domain-URL kopieren; mehrere Projekte
  lassen sich per Checkbox auswählen und gemeinsam löschen (eine Rückfrage,
  optional inkl. Dateien; ein Fehler bei einem Projekt bricht den Rest nicht ab)
- Dashboard: Schnellstatus (laufende Dienste, Web-Stack, Projektanzahl)
- **Neuer Reiter „Logs“:** Die Logs beliebig vieler Container (Datendienste
  und Web-Stack) lassen sich zusammen anzeigen, zeitlich zusammengeführt und
  je Quelle farbig gekennzeichnet. Auswahl per Schaltflächen (merkt sich die
  letzte Auswahl; „Laufende“, „Alle“, „Keine“), Zeilenzahl (100–1000), Suche,
  Live-Modus (alle 3 s) und „Alles kopieren“
- Toast-Meldungen (`Toaster.svelte`, Store `toast.js`) statt `alert()`;
  gemeinsame Bausteine `StatusBadge`, `CopyButton`, `EmptyState`

### Geändert

- **Nginx einzeln starten startet kein PHP-FPM mehr:** Nur „Web-Stack
  starten“ (und „Öffnen“ bei einem Projekt) startet zusätzlich die benötigten
  PHP-FPM-Container. Läuft der Proxy ohne das PHP-FPM eines Projekts, liefert
  das Projekt eine 503-Seite („PHP-FPM 8.6 ist nicht gestartet“); Nginx
  startet trotzdem. Beim Start, Stopp oder Neustart einzelner PHP-FPM-
  Container werden die vHosts neu geschrieben und Nginx lädt neu
- Lösch-Abfragen für Dienste, Projekte und Datenbanken nutzen den neuen
  Dialog statt verketteter `confirm()`-Aufrufe. Bei Diensten und Projekten
  gibt es eine Checkbox „Persistente Daten ebenfalls löschen“ bzw.
  „Projektdateien ebenfalls löschen“ (standardmäßig aus); der Button-Text
  passt sich an
- Die Projekte-Seite zeigt den tatsächlichen Proxy-Port statt fest 8080;
  „Im Browser öffnen“ nutzt ebenfalls den eingestellten Port
- Container-Aktionen (Starten, Stoppen, Entfernen, Port-Wechsel, Web-Stack)
  werden im Backend nacheinander ausgeführt (`AppState::lock_ops`), damit
  sich parallele Aktionen nicht in die Quere kommen

### Behoben

- **Lange Ladezeiten unter WSL:** Jeder Podman-Aufruf dauerte 2–4 Sekunden,
  weil Podman beim Start neun OCI-Runtimes im `PATH` sucht und der
  angehängte Windows-`PATH` (`/mnt/c/...`) dabei sehr langsam ist. Engine-
  Aufrufe laufen unter WSL jetzt mit bereinigtem `PATH` (`system/path.rs`;
  das Verzeichnis von `podman`/`docker` bleibt erhalten) und brauchen
  ca. 0,03 Sekunden. Auf normalem Linux ändert sich nichts
- Beim Scrollen bis zum Listenende rutschte die ganze Oberfläche (Sidebar
  inkl.) nach oben: Das Dokument selbst war scrollbar. Gescrollt wird jetzt
  nur noch im Inhaltsbereich
- Fehlermeldungen erscheinen als Toast statt als blockierendes `alert()`-Fenster
- Fehler beim Löschen von Projekten und Datenbanken werden jetzt angezeigt
  statt stillschweigend verschluckt
- Ist ein Port bereits belegt, meldet Taurigon das vor dem Start
  verständlich (mit Hinweis auf die Dienste-Seite) statt eine Podman-/
  Docker-Fehlermeldung durchzureichen
- Ungültige Zeilen in `port_overrides` werden beim Laden einzeln
  übersprungen (es gilt der Standardport), statt alle Dienst-Aktionen zu
  blockieren

### Sicherheit

- Entfernen und Port-Wechsel fassen nur Container mit dem Label
  `taurigon=true` an; ein fremder Container mit gleichem Namen wird nicht
  gestoppt oder entfernt
- Werte von Umgebungsvariablen (`-e KEY=VALUE`, z. B. Datenbank-Passwörter)
  erscheinen in Fehlermeldungen von `run`/`create` nur noch als `KEY=***`

### Hinweis

Container, die vor 0.2.0 angelegt wurden, können ihre Ports noch an
`0.0.0.0` veröffentlichen, bis sie einmal entfernt und neu erzeugt werden
(siehe Upgrade-Hinweis bei 0.2.0). Ein Port-Wechsel erzeugt den Container
ebenfalls neu.

---

## [0.2.0] – 2026-08-28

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
