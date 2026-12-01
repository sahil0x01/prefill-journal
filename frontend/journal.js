import { Editor } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import Placeholder from "@tiptap/extension-placeholder";

const enc = new TextEncoder();
const dec = new TextDecoder();

function b64(buffer) {
  const bytes = new Uint8Array(buffer);
  let s = "";
  for (let i = 0; i < bytes.length; i++) s += String.fromCharCode(bytes[i]);
  return btoa(s);
}
function fromB64(s) {
  const bin = atob(s);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return bytes;
}

async function deriveKey(passphrase, salt) {
  const baseKey = await crypto.subtle.importKey("raw", enc.encode(passphrase), "PBKDF2", false, ["deriveKey"]);
  return crypto.subtle.deriveKey(
    { name: "PBKDF2", salt: salt, iterations: 100000, hash: "SHA-256" },
    baseKey,
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt", "decrypt"]
  );
}

async function encryptPayload(passphrase, plaintext) {
  const salt = crypto.getRandomValues(new Uint8Array(16));
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const key = await deriveKey(passphrase, salt);
  const ct = await crypto.subtle.encrypt({ name: "AES-GCM", iv: iv }, key, enc.encode(plaintext));
  return { ciphertext: b64(ct), iv: b64(iv), salt: b64(salt) };
}

async function decryptPayload(passphrase, entry) {
  const salt = fromB64(entry.salt);
  const iv = fromB64(entry.iv);
  const ct = fromB64(entry.ciphertext);
  const key = await deriveKey(passphrase, salt);
  const pt = await crypto.subtle.decrypt({ name: "AES-GCM", iv: iv }, key, ct);
  return JSON.parse(dec.decode(pt));
}

function setStatus(msg) {
  const el = document.getElementById("entry-status");
  if (el) el.textContent = msg;
}

let editor = null;

async function loadEntries() {
  const container = document.getElementById("entries");
  if (!container) return;
  container.innerHTML = "";
  let entries = [];
  try {
    const res = await fetch("/api/entries");
    if (!res.ok) throw new Error("load failed");
    entries = await res.json();
  } catch (e) {
    container.textContent = "Failed to load entries.";
    return;
  }
  const pass = (document.getElementById("unlock-pass") || {}).value || "";
  for (const e of entries) {
    const card = document.createElement("div");
    card.className = "pixel flex flex-col gap-2 bg-surface p-4 [--drop:4px]";

    const meta = document.createElement("div");
    meta.className = "flex items-center justify-between gap-2";
    const date = document.createElement("span");
    date.className = "font-mono text-xs text-subtle";
    date.textContent = new Date(Number(e.created_at) * 1000).toLocaleString();
    const del = document.createElement("button");
    del.className = "text-sm text-red underline";
    del.textContent = "Delete";
    del.addEventListener("click", async () => {
      await fetch("/api/entries/delete", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ id: e.id }),
      });
      loadEntries();
    });
    meta.appendChild(date);
    meta.appendChild(del);
    card.appendChild(meta);

    const body = document.createElement("div");
    body.className = "prose prose-sm max-w-none text-sm";
    if (pass) {
      try {
        const payload = await decryptPayload(pass, e);
        if (payload.title) {
          const t = document.createElement("p");
          t.className = "font-medium";
          t.textContent = payload.title;
          body.appendChild(t);
        }
        const content = document.createElement("div");
        content.innerHTML = payload.body || "";
        body.appendChild(content);
      } catch (err) {
        body.textContent = "[locked or wrong passphrase]";
      }
    } else {
      body.textContent = "[enter passphrase to unlock]";
    }
    card.appendChild(body);
    container.appendChild(card);
  }
  if (entries.length === 0) {
    container.textContent = "No entries yet.";
  }
}

document.addEventListener("DOMContentLoaded", () => {
  const editorEl = document.getElementById("entry-editor");
  if (editorEl) {
    editor = new Editor({
      element: editorEl,
      extensions: [
        StarterKit,
        Placeholder.configure({ placeholder: "Write privately..." }),
      ],
      content: "",
    });
  }

  const saveBtn = document.getElementById("entry-save");
  if (saveBtn) {
    saveBtn.addEventListener("click", async () => {
      const title = (document.getElementById("entry-title") || {}).value || "";
      const body = editor ? editor.getHTML() : "";
      const pass = (document.getElementById("entry-pass") || {}).value || "";
      if (!pass) {
        setStatus("Passphrase is required.");
        return;
      }
      try {
        setStatus("Encrypting...");
        const payload = JSON.stringify({ title: title, body: body });
        const { ciphertext, iv, salt } = await encryptPayload(pass, payload);
        const res = await fetch("/api/entries", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ title: "", ciphertext: ciphertext, iv: iv, salt: salt }),
        });
        if (!res.ok) throw new Error("save failed");
        if (document.getElementById("entry-title")) document.getElementById("entry-title").value = "";
        if (editor) editor.commands.clearContent();
        setStatus("Saved (encrypted).");
        loadEntries();
      } catch (e) {
        setStatus("Failed to save: " + e.message);
      }
    });
  }
  const unlock = document.getElementById("unlock-pass");
  if (unlock) unlock.addEventListener("input", loadEntries);
  loadEntries();
});