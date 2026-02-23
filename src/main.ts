import { createApp } from "vue";
import App from "./App.vue";
import { register, unregisterAll } from "@tauri-apps/plugin-global-shortcut";
import * as api from "./api";

// NOTE: Global shortcuts are registered here; they are app-lifecycle scoped.
// These shortcuts fire even when the window is not focused.
async function registerShortcuts() {
  try {
    await unregisterAll();

    // Ctrl+F2 — Pause / Resume linker
    await register("Ctrl+F2", async () => {
      try {
        const state = await api.getLinkerState();
        if (state === "Paused") {
          await api.resumeLinker();
        } else if (state !== "Idle") {
          await api.pauseLinker();
        }
      } catch {
        // Ignore
      }
    });

    // Ctrl+F3 — Stop linker
    await register("Ctrl+F3", async () => {
      try {
        await api.stopLinker();
      } catch {
        // Ignore
      }
    });
  } catch (err) {
    // Plugin may not be available in browser dev mode
    console.warn("Global shortcut registration failed:", err);
  }
}

registerShortcuts();

const app = createApp(App);
app.mount("#app");
