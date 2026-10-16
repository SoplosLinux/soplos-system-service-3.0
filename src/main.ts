import "./styles/global.css";
import App from "./App.svelte";
import { i18nReady } from "./i18n";

// Desktop app: no browser context menu in release builds.
if (!import.meta.env.DEV) {
  document.addEventListener("contextmenu", (e) => e.preventDefault());
}

// The dictionary must be loaded before the first render, or keys flash raw.
i18nReady.then(() => {
  new App({ target: document.getElementById("app")! });
});
