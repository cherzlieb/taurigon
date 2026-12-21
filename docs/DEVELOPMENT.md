# 🛠️ Entwicklung

Anleitung für Mitwirkende und zum lokalen Aufsetzen der Entwicklungsumgebung.

---

## Voraussetzungen

| Tool | Zweck |
|---|---|
| **Rust** (≥ 1.92, siehe `rust-version` in `src-tauri/Cargo.toml`) | Backend |
| **rustfmt** & **clippy** | Formatierung & Linting (für `bun run check`) |
| **Bun** | Frontend-Paketmanager & Runtime |
| **Podman** oder **Docker** | Container-Engine (zur Laufzeit) |

Mit rustup installiert: `rustup component add rustfmt clippy`.

> 💡 Das Projekt hält Abhängigkeiten bewusst klein. Alle npm-Pakete sind in
> `package.json` auf feste Versionen gepinnt (kein `^`/`~`). Neue Pakete nur
> nach Rücksprache aufnehmen.

### System-Dependencies (Tauri)

**Arch / CachyOS:**

```bash
sudo pacman -S base-devel webkit2gtk-4.1 libappindicator-gtk3 librsvg
```

**Fedora:**

```bash
sudo dnf install webkit2gtk4.1-devel libappindicator-gtk3-devel librsvg2-devel
```

---

## Setup

```bash
git clone https://github.com/cherzlieb/taurigon.git
cd taurigon
bun install
bun run tauri dev
```

Beim ersten Start dauert der Rust-Build einige Minuten (alle Dependencies werden kompiliert). Nachfolgende Starts sind deutlich schneller.

---

## Nützliche Befehle

| Befehl | Zweck |
|---|---|
| `bun run tauri dev` | App im Dev-Modus (Hot-Reload) |
| `bun run tauri build` | Produktions-Build |
| `bun run build` | Nur das Frontend bauen (nach `build/`) |
| `bun run check` | Alle Prüfungen vor einem Commit (siehe unten) |
| `cargo fmt` | Rust-Code formatieren (in `src-tauri/`) |
| `cargo clippy --all-targets` | Rust-Linting (in `src-tauri/`) |
| `cargo test` | Rust-Unit-Tests ausführen (in `src-tauri/`) |
| `cargo doc --open` | Rust-Doku generieren & öffnen |

> 💡 Für ausführlichere Logs: `RUST_LOG=debug bun run tauri dev`

---

## Prüfungen (`bun run check`)

`bun run check` führt `scripts/check.sh` aus (direkt auch per
`bash scripts/check.sh`) und bricht beim ersten Fehler ab. Geprüft wird
nacheinander:

| Schritt | Befehl |
|---|---|
| Rust-Formatierung | `cargo fmt --check` |
| Rust-Linting (Warnungen sind Fehler) | `cargo clippy --all-targets -- -D warnings` |
| Rust-Unit-Tests | `cargo test` |
| Frontend-Tests (Stores) | `bun test src/lib/stores/` |
| Frontend-Build | `bun run build` |

Die Cargo-Befehle laufen in `src-tauri/`. Vor jedem Commit sollte
`bun run check` fehlerfrei durchlaufen.

Es gibt **bewusst kein CI** (keine GitHub Actions). `bun run check` ist die
einzige automatische Prüfung und wird lokal ausgeführt.

Seit der Umstellung auf JavaScript gibt es keine Typprüfung des Frontends mehr
(kein TypeScript, kein `svelte-check`). Fehler im Frontend fallen beim
`bun run build` auf oder werden im Editor über die JSDoc-Typen angezeigt
(siehe [Frontend](#frontend)).

### Tests schreiben

Rust-Unit-Tests stehen als `#[cfg(test)]`-Modul direkt in der jeweiligen
Quelldatei, z. B. am Ende von `src-tauri/src/web/catalog.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn php_container_name_and_image() {
        assert_eq!(php_container_name("8.3"), "taurigon-php83");
    }
}
```

Ausführen mit `cargo test` in `src-tauri/` (oder über `bun run check`).

Frontend-Tests stehen als `*.test.js` neben dem getesteten Store in
`src/lib/stores/` (z. B. `dialog.test.js`, `port.test.js`). Sie nutzen
`node:test` und `node:assert/strict`, kein zusätzliches Test-Framework.
Reine Logik gehört in eigene Dateien bzw. Funktionen ohne `invoke` (wie
`port.js` oder die Hilfsfunktionen oben in `ssl.js`). Welche Tauri-Commands
mit welchen Argumenten aufgerufen werden, prüfen Vertragstests wie
`ssl.invoke.test.js`: Sie ersetzen `window.__TAURI_INTERNALS__.invoke`
durch einen Stub, der die Aufrufe protokolliert. Ausführen mit
`bun test src/lib/stores/` (oder über `bun run check`).

---

## Code-Konventionen

### Rust

- **Dokumentation:** Alle öffentlichen Funktionen/Typen mit `///`-Doc-Comments (Sektionen `# Arguments`, `# Returns`, `# Errors`).
- **Fehlerbehandlung:** Typisierte Fehler via `thiserror`; keine `unwrap()` in produktivem Code (Ausnahme: dokumentierte Invarianten).
- **Async:** Container-Operationen sind `async` (blockieren die UI nicht).

### Frontend

- **Sprache:** JavaScript (kein TypeScript). Svelte-Komponenten nutzen
  `<script>` ohne `lang="ts"`, Stores sind `.js`-Dateien.
- **Typen:** Per JSDoc (`@param`, `@returns`, `@type`, `@typedef`).
  `jsconfig.json` aktiviert `checkJs`, damit der Editor Typfehler anzeigt.
- **Imports:** Über den Alias `#lib/…` (definiert unter `imports` in
  `package.json` und `paths` in `jsconfig.json`), z. B.
  `import { theme } from "#lib/stores/theme";`.
- **State:** Geteilter Zustand in `src/lib/stores/` (Svelte Stores).
- **Komponenten:** Wiederverwendbares in `src/lib/components/`.
- **Styling:** Ausschließlich TailwindCSS-Klassen.
- **Icons:** Lucide (`@lucide/svelte`, keine Emojis in der UI).

### Tailwind 4

Tailwind läuft in Version 4 als Vite-Plugin (`@tailwindcss/vite`, eingebunden
in `vite.config.js`). Es gibt **keine** `tailwind.config.js` und keine
`postcss.config.js` mehr. Die gesamte Konfiguration steht in `src/app.css`:

- `@import "tailwindcss";` bindet Tailwind ein.
- `@custom-variant dark (…)` steuert den Dark-Mode über `<html class="dark">`.
- `@theme inline { … }` definiert die Akzentfarben (`accent`, `accent-500`,
  `accent-600`) über CSS-Variablen, die zur Laufzeit gesetzt werden.
- `@theme { … }` definiert die Status-Farben (`status-running` usw.).
- Ein `@layer base`-Block stellt einige Standards von Tailwind 3 wieder her
  (Rahmenfarbe, Placeholder-Farbe, `cursor: pointer` bei Buttons).

Neue Theme-Farben oder -Werte gehören als CSS-Variable in einen `@theme`-Block
in `src/app.css`, z. B. `--color-status-paused: #a855f7;` ergibt die Klassen
`bg-status-paused`, `text-status-paused` usw.

---

## Architektur-Prinzipien

1. **`commands.rs` bleibt dünn** – nur Wrapper, Fachlogik in den Modulen.
2. **Engine-agnostisch** – neue Features arbeiten gegen das `ContainerEngine`-Trait, nie direkt gegen Podman/Docker.
3. **Rootless zuerst** – jede neue Funktion muss ohne Root auskommen (oder den Root-Bedarf klar dokumentieren).
4. **Eingaben per Allowlist prüfen, keine Shell** – Werte aus dem Frontend, die in Container-Befehle, SQL, Dateinamen oder Nginx-Configs einfließen, werden im Backend gegen eine Allowlist geprüft (Beispiele: `validate_name` in `projects/mod.rs`, `validate_ident` in `database/mod.rs`). Befehle werden als Argument-Liste übergeben, nie als Shell-String.
5. **Nur lokal erreichbar** – Container-Ports werden ausschließlich an `127.0.0.1` gebunden (`PUBLISH_HOST` in `engine/mod.rs`). Host-Ports immer über `EffectivePorts` (`ports/mod.rs`) ermitteln, nie fest eintragen – der Nutzer kann sie ändern.
6. **Container-Aktionen sperren** – Commands, die Container anlegen, starten, stoppen oder entfernen, holen sich zuerst `state.lock_ops().await` und halten den Guard bis zum Ende. Nicht verschachteln (der Lock ist nicht reentrant). Vor dem Entfernen `ensure_managed` aufrufen, damit nur Container mit dem Label `taurigon=true` angefasst werden.

Siehe [ARCHITECTURE.md](ARCHITECTURE.md) für Details.

---

## Neuen Tauri-Command hinzufügen

1. Fachlogik im passenden Modul implementieren (z. B. `services/mod.rs`).
2. Dünnen Wrapper in `commands.rs` anlegen (`#[tauri::command]`).
3. Command in `main.rs` im `invoke_handler!` registrieren.
4. Im Frontend via `invoke("cmd_name", { args })` aufrufen.

**Beispiel (Rust):**

```rust
// 1. Logik in services/mod.rs
impl ServiceManager<'_> {
    pub async fn beispiel(&self) -> EngineResult<String> {
        // ...
    }
}

// 2. Wrapper in commands.rs
#[tauri::command]
pub async fn cmd_beispiel(state: State<'_, AppState>) -> Result<String, String> {
    // Nur bei Container-Aktionen (anlegen/starten/stoppen/entfernen) nötig.
    let _ops = state.lock_ops().await;
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let manager = ServiceManager::new(engine.as_ref(), load_ports(&state)?);
    manager.beispiel().await.map_err(|e| e.to_string())
}

// 3. Registrieren in main.rs
.invoke_handler(tauri::generate_handler![
    // ...
    commands::cmd_beispiel,
])
```

**Beispiel (Frontend):**

```js
import { invoke } from "@tauri-apps/api/core";

const result = /** @type {string} */ (await invoke("cmd_beispiel"));
```

Der JSDoc-Cast in Klammern ersetzt das frühere TypeScript-Generic
`invoke<string>(…)`.

---

## Neuen Dienst hinzufügen

Dienste sind im `ServiceKind`-Enum in `src-tauri/src/services/catalog.rs` definiert. Um einen neuen hinzuzufügen:

1. Variante zum `ServiceKind`-Enum ergänzen.
2. In `ALL`, `id()`, `from_id()`, `display_name()`, `container_name()`, `image()`, `default_host_port()`, `container_port()` und `build_spec()` behandeln.
3. In `src-tauri/src/ports/mod.rs` das neue Port-Ziel in `PortTarget::ALL` und `index()` aufnehmen und die Array-Größe von `EffectivePorts` anpassen. Der Standard-Port darf mit keinem anderen Dienst und nicht mit dem Proxy (8080 HTTP, 8443 HTTPS) kollidieren.
4. Fertig – die UI listet den Dienst automatisch, inklusive Port-Editor.

---

## Neue Einstellung hinzufügen

Frontend-Einstellungen leben in `src/lib/stores/settings.js` und werden per `persistedString` automatisch in `localStorage` gespeichert. `persistedString` ist eine modulinterne Hilfsfunktion, neue Einstellungen werden deshalb direkt in dieser Datei ergänzt:

```js
/** Kurze Beschreibung der Einstellung. */
export const meineEinstellung = persistedString("meineEinstellung", "default");
```

In der Einstellungsseite (`src/routes/settings/+page.svelte`) eine neue `<section>` mit `bind:value={$meineEinstellung}` ergänzen.

---

## Debugging-Tipps

| Problem | Ansatz |
|---|---|
| Backend-Fehler | `RUST_LOG=debug` für ausführliche Logs |
| Container-Probleme | Direkt prüfen: `podman ps -a`, `podman logs <name>` |
| DB-Inhalt prüfen | `sqlite3 ~/.local/share/taurigon/taurigon.db` |
| Frontend-State | Browser-DevTools in der WebView (Rechtsklick → Inspect) |
| Netzwerk prüfen | `podman network ls`, `podman network inspect taurigon-net` |

---

## Aufräumen (Reset der Umgebung)

Falls die lokale Umgebung zurückgesetzt werden soll:

```bash
# Alle Taurigon-Container entfernen
podman rm -f $(podman ps -aq --filter "label=taurigon=true")

# Netzwerk entfernen
podman network rm taurigon-net

# App-Daten löschen (Achtung: löscht Projekte & DB-Daten!)
rm -rf ~/.local/share/taurigon
```
