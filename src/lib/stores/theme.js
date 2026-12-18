/**
 * Theme-Store: verwaltet Dark-/Light-Mode.
 *
 * Persistiert die Wahl in localStorage und setzt die `dark`-Klasse auf
 * `<html>`, worauf Tailwind (darkMode: "class") reagiert.
 */
import { writable } from "svelte/store";
import { browser } from "$app/env";

/** @typedef {"light" | "dark"} Theme */

/**
 * Liest das gespeicherte Theme oder fällt auf "dark" zurück.
 * @returns {Theme}
 */
function initialTheme() {
  if (!browser) return "dark";
  const stored = localStorage.getItem("theme");
  return stored === "light" || stored === "dark" ? stored : "dark";
}

/**
 * Wendet das Theme auf das <html>-Element an.
 * @param {Theme} theme
 */
function applyTheme(theme) {
  if (!browser) return;
  const root = document.documentElement;
  if (theme === "dark") {
    root.classList.add("dark");
  } else {
    root.classList.remove("dark");
  }
}

function createThemeStore() {
  const { subscribe, set, update } = writable(initialTheme());

  return {
    subscribe,
    /**
     * Setzt ein konkretes Theme.
     * @param {Theme} theme
     */
    set(theme) {
      if (browser) localStorage.setItem("theme", theme);
      applyTheme(theme);
      set(theme);
    },
    /** Wechselt zwischen Dark und Light. */
    toggle() {
      update((current) => {
        /** @type {Theme} */
        const next = current === "dark" ? "light" : "dark";
        if (browser) localStorage.setItem("theme", next);
        applyTheme(next);
        return next;
      });
    },
    /** Wendet das initial geladene Theme an (beim App-Start aufrufen). */
    init() {
      applyTheme(initialTheme());
    },
  };
}

export const theme = createThemeStore();
