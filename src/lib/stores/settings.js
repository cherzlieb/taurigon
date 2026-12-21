/**
 * App-Einstellungen (persistiert in localStorage).
 */
import { writable } from "svelte/store";
import { browser } from "$app/env";

/**
 * Erstellt einen String-Store, der automatisch in localStorage persistiert.
 * @param {string} key
 * @param {string} initial
 * @returns {import("svelte/store").Writable<string>}
 */
function persistedString(key, initial) {
  const start = browser ? localStorage.getItem(key) ?? initial : initial;
  const store = writable(start);
  if (browser) {
    store.subscribe((value) => localStorage.setItem(key, value));
  }
  return store;
}

/**
 * Editor-Befehl zum Öffnen von Projekten.
 * Template mit optionalem `{path}`-Platzhalter. Default: VS Code.
 */
export const editorCommand = persistedString("editorCommand", "code {path}");
