import { settings } from "./sites.js";

// The worker hears about changes from storage.
const chosen = await settings();
for (const box of document.querySelectorAll("input")) {
  box.checked = chosen[box.id];
  box.addEventListener("change", () => chrome.storage.local.set({ [box.id]: box.checked }));
}
document.body.dataset.ready = "";
