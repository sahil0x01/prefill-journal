(function () {
  "use strict";

  var STORAGE_KEY = "prefill.vault.key";
  var DEFAULT_ITERATIONS = 310000;
  var AAD = "prefill-journal:v1";
  var encoder = new TextEncoder();
  var decoder = new TextDecoder();

  function cryptoApi() {
    if (!window.crypto || !window.crypto.subtle) {
      throw new Error(
        "Encryption needs HTTPS (or localhost) and a browser with Web Crypto.",
      );
    }
    return window.crypto.subtle;
  }

  function randomBytes(length) {
    var bytes = new Uint8Array(length);
    window.crypto.getRandomValues(bytes);
    return bytes;
  }

  function bytesToBase64(input) {
    var bytes = input instanceof Uint8Array ? input : new Uint8Array(input);
    var binary = "";
    var chunk = 0x8000;
    for (var i = 0; i < bytes.length; i += chunk) {
      binary += String.fromCharCode.apply(
        null,
        bytes.subarray(i, i + chunk),
      );
    }
    return window.btoa(binary);
  }

  function base64ToBytes(value) {
    var binary = window.atob(String(value || ""));
    var bytes = new Uint8Array(binary.length);
    for (var i = 0; i < binary.length; i += 1) {
      bytes[i] = binary.charCodeAt(i);
    }
    return bytes;
  }

  async function deriveKey(passphrase, salt, iterations) {
    var subtle = cryptoApi();
    var material = await subtle.importKey(
      "raw",
      encoder.encode(passphrase),
      "PBKDF2",
      false,
      ["deriveKey"],
    );
    return subtle.deriveKey(
      {
        name: "PBKDF2",
        salt: salt,
        iterations: iterations,
        hash: "SHA-256",
      },
      material,
      { name: "AES-GCM", length: 256 },
      false,
      ["encrypt", "decrypt"],
    );
  }

  async function wrapRawKey(passphrase, rawKey, iterations) {
    var subtle = cryptoApi();
    var salt = randomBytes(16);
    var iv = randomBytes(12);
    var wrappingKey = await deriveKey(passphrase, salt, iterations);
    var wrapped = await subtle.encrypt(
      {
        name: "AES-GCM",
        iv: iv,
        additionalData: encoder.encode(AAD + ":vault-key"),
      },
      wrappingKey,
      rawKey,
    );
    return {
      salt: bytesToBase64(salt),
      iterations: iterations,
      iv: bytesToBase64(iv),
      wrapped: bytesToBase64(wrapped),
    };
  }

  async function createWrappedKey(passphrase, iterations) {
    var rawKey = randomBytes(32);
    var wrapped = await wrapRawKey(
      passphrase,
      rawKey,
      iterations || DEFAULT_ITERATIONS,
    );
    wrapped.rawKey = rawKey;
    return wrapped;
  }

  async function unwrapRawKey(passphrase, salt, iterations, iv, wrapped) {
    var subtle = cryptoApi();
    var wrappingKey = await deriveKey(
      passphrase,
      base64ToBytes(salt),
      Number(iterations) || DEFAULT_ITERATIONS,
    );
    var raw = await subtle.decrypt(
      {
        name: "AES-GCM",
        iv: base64ToBytes(iv),
        additionalData: encoder.encode(AAD + ":vault-key"),
      },
      wrappingKey,
      base64ToBytes(wrapped),
    );
    return new Uint8Array(raw);
  }

  async function importVaultKey(rawKey) {
    return cryptoApi().importKey("raw", rawKey, { name: "AES-GCM" }, false, [
      "encrypt",
      "decrypt",
    ]);
  }

  function storedRawKey() {
    var value = null;
    try {
      value = window.sessionStorage.getItem(STORAGE_KEY);
    } catch (error) {
      return null;
    }
    if (!value) {
      return null;
    }
    try {
      return base64ToBytes(value);
    } catch (error) {
      window.sessionStorage.removeItem(STORAGE_KEY);
      return null;
    }
  }

  function rememberRawKey(rawKey) {
    try {
      window.sessionStorage.setItem(STORAGE_KEY, bytesToBase64(rawKey));
    } catch (error) {
      throw new Error("This browser will not keep the vault key in session storage.");
    }
  }

  function forgetKey() {
    try {
      window.sessionStorage.removeItem(STORAGE_KEY);
    } catch (error) {
      /* no-op */
    }
  }

  async function getVaultKey() {
    var raw = storedRawKey();
    if (!raw) {
      return null;
    }
    try {
      return await importVaultKey(raw);
    } catch (error) {
      forgetKey();
      return null;
    }
  }

  async function hasKey() {
    return (await getVaultKey()) !== null;
  }

  async function encryptField(field, plaintext) {
    var key = await getVaultKey();
    if (!key) {
      throw new Error("The journal is locked.");
    }
    var iv = randomBytes(12);
    var ciphertext = await cryptoApi().encrypt(
      {
        name: "AES-GCM",
        iv: iv,
        additionalData: encoder.encode(AAD + ":" + field),
      },
      key,
      encoder.encode(String(plaintext)),
    );
    return "v1." + bytesToBase64(iv) + "." + bytesToBase64(ciphertext);
  }

  async function decryptField(field, ciphertext) {
    var key = await getVaultKey();
    if (!key) {
      throw new Error("The journal is locked.");
    }
    var parts = String(ciphertext || "").split(".");
    if (parts.length !== 3 || parts[0] !== "v1") {
      throw new Error("Unknown ciphertext format.");
    }
    var plaintext = await cryptoApi().decrypt(
      {
        name: "AES-GCM",
        iv: base64ToBytes(parts[1]),
        additionalData: encoder.encode(AAD + ":" + field),
      },
      key,
      base64ToBytes(parts[2]),
    );
    return decoder.decode(plaintext);
  }

  var MEDIA_MAGIC = new Uint8Array([0x50, 0x4d, 0x44, 0x31]);
  var MEDIA_OVERHEAD = MEDIA_MAGIC.length + 12 + 16;

  async function encryptBytes(field, input) {
    var key = await getVaultKey();
    if (!key) {
      throw new Error("The journal is locked.");
    }
    var bytes = input instanceof Uint8Array ? input : new Uint8Array(input);
    var iv = randomBytes(12);
    var ciphertext = await cryptoApi().encrypt(
      {
        name: "AES-GCM",
        iv: iv,
        additionalData: encoder.encode(AAD + ":" + field),
      },
      key,
      bytes,
    );
    var header = MEDIA_MAGIC.length + 12;
    var payload = new Uint8Array(header + ciphertext.byteLength);
    payload.set(MEDIA_MAGIC, 0);
    payload.set(iv, MEDIA_MAGIC.length);
    payload.set(new Uint8Array(ciphertext), header);
    return payload;
  }

  async function decryptBytes(field, input) {
    var key = await getVaultKey();
    if (!key) {
      throw new Error("The journal is locked.");
    }
    var payload = input instanceof Uint8Array ? input : new Uint8Array(input);
    if (payload.byteLength <= MEDIA_OVERHEAD) {
      throw new Error("Unknown media ciphertext format.");
    }
    for (var i = 0; i < MEDIA_MAGIC.length; i += 1) {
      if (payload[i] !== MEDIA_MAGIC[i]) {
        throw new Error("Unknown media ciphertext format.");
      }
    }
    var iv = payload.slice(MEDIA_MAGIC.length, MEDIA_MAGIC.length + 12);
    var ciphertext = payload.slice(MEDIA_MAGIC.length + 12);
    var plaintext = await cryptoApi().decrypt(
      {
        name: "AES-GCM",
        iv: iv,
        additionalData: encoder.encode(AAD + ":" + field),
      },
      key,
      ciphertext,
    );
    return new Uint8Array(plaintext);
  }

  var ALLOWED_TAGS = new Set([
    "p",
    "div",
    "br",
    "strong",
    "em",
    "s",
    "code",
    "pre",
    "h2",
    "h3",
    "ul",
    "ol",
    "li",
    "blockquote",
    "hr",
  ]);
  var DROPPED_TAGS = new Set([
    "script",
    "style",
    "iframe",
    "object",
    "embed",
    "svg",
    "math",
    "link",
    "meta",
    "base",
    "form",
    "input",
    "button",
    "textarea",
    "select",
    "option",
    "template",
    "noscript",
  ]);

  function cleanNode(node, fragment) {
    for (var i = 0; i < node.childNodes.length; i += 1) {
      var child = node.childNodes[i];
      if (child.nodeType === Node.TEXT_NODE) {
        fragment.appendChild(document.createTextNode(child.textContent));
        continue;
      }
      if (child.nodeType !== Node.ELEMENT_NODE) {
        continue;
      }
      var tag = child.tagName.toLowerCase();
      if (DROPPED_TAGS.has(tag)) {
        continue;
      }
      if (!ALLOWED_TAGS.has(tag)) {
        cleanNode(child, fragment);
        continue;
      }
      var element = document.createElement(tag);
      // The only attributes that survive are numeric encrypted-media ids
      // paired with one of the three media kinds. No src, style or handler
      // from stored HTML is ever trusted.
      if (tag === "div") {
        var mediaId = child.getAttribute("data-media-id") || "";
        var mediaKind = child.getAttribute("data-media-kind") || "";
        if (
          /^[1-9][0-9]{0,19}$/.test(mediaId) &&
          /^(image|video|audio)$/.test(mediaKind)
        ) {
          element.setAttribute("data-media-id", mediaId);
          element.setAttribute("data-media-kind", mediaKind);
        }
      }
      if (tag === "br" || tag === "hr") {
        fragment.appendChild(element);
        continue;
      }
      cleanNode(child, element);
      fragment.appendChild(element);
    }
  }

  function sanitizeHtml(input) {
    var document = new DOMParser().parseFromString(String(input || ""), "text/html");
    var fragment = document.createDocumentFragment();
    cleanNode(document.body, fragment);
    var container = document.createElement("div");
    container.appendChild(fragment);
    return container.innerHTML;
  }

  function plainText(input) {
    var container = document.createElement("div");
    container.innerHTML = sanitizeHtml(input);
    return container.textContent || "";
  }

  function wordCount(input) {
    var text = plainText(input).trim();
    return text ? text.split(/\s+/).length : 0;
  }

  function mediaCounts(input) {
    var container = document.createElement("div");
    container.innerHTML = sanitizeHtml(input);
    var counts = { image: 0, video: 0, audio: 0 };
    container.querySelectorAll("[data-media-id]").forEach(function (element) {
      var kind = element.getAttribute("data-media-kind");
      if (counts[kind] !== undefined) {
        counts[kind] += 1;
      }
    });
    return counts;
  }

  function mediaSummary(input) {
    var counts = mediaCounts(input);
    var parts = [];
    if (counts.image) {
      parts.push(counts.image + (counts.image === 1 ? " photo" : " photos"));
    }
    if (counts.video) {
      parts.push(counts.video + (counts.video === 1 ? " video" : " videos"));
    }
    if (counts.audio) {
      parts.push(
        counts.audio + (counts.audio === 1 ? " audio file" : " audio files"),
      );
    }
    if (parts.length < 2) {
      return parts[0] || "";
    }
    return parts.slice(0, -1).join(", ") + " and " + parts[parts.length - 1];
  }

  function escapeHtml(value) {
    return String(value)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function htmlToMarkdown(input) {
    var container = document.createElement("div");
    container.innerHTML = sanitizeHtml(input);

    function inline(node) {
      var output = "";
      for (var i = 0; i < node.childNodes.length; i += 1) {
        var child = node.childNodes[i];
        if (child.nodeType === Node.TEXT_NODE) {
          output += child.textContent;
          continue;
        }
        if (child.nodeType !== Node.ELEMENT_NODE) {
          continue;
        }
        var tag = child.tagName.toLowerCase();
        var inner = inline(child);
        if (tag === "strong") {
          output += "**" + inner + "**";
        } else if (tag === "em") {
          output += "_" + inner + "_";
        } else if (tag === "s") {
          output += "~~" + inner + "~~";
        } else if (tag === "code") {
          output += "`" + inner + "`";
        } else if (tag === "br") {
          output += "\n";
        } else if (tag === "div" && child.hasAttribute("data-media-id")) {
          var kind = child.getAttribute("data-media-kind");
          output +=
            "[" +
            (kind === "image"
              ? "Photo"
              : kind === "video"
                ? "Video"
                : "Audio") +
            " attached]";
        } else {
          output += inner;
        }
      }
      return output;
    }

    function blocks(node, prefix) {
      var lines = [];
      for (var i = 0; i < node.childNodes.length; i += 1) {
        var child = node.childNodes[i];
        if (child.nodeType === Node.TEXT_NODE) {
          var text = child.textContent.trim();
          if (text) {
            lines.push(prefix + text);
          }
          continue;
        }
        if (child.nodeType !== Node.ELEMENT_NODE) {
          continue;
        }
        var tag = child.tagName.toLowerCase();
        if (tag === "p") {
          lines.push(prefix + inline(child));
        } else if (tag === "div" && child.hasAttribute("data-media-id")) {
          var mediaKind = child.getAttribute("data-media-kind");
          lines.push(
            "\n[" +
              (mediaKind === "image"
                ? "Photo"
                : mediaKind === "video"
                  ? "Video"
                  : "Audio") +
              " attached]",
          );
        } else if (tag === "h2") {
          lines.push("\n## " + inline(child));
        } else if (tag === "h3") {
          lines.push("\n### " + inline(child));
        } else if (tag === "blockquote") {
          lines.push(
            inline(child)
              .split("\n")
              .map(function (line) {
                return "> " + line;
              })
              .join("\n"),
          );
        } else if (tag === "pre") {
          lines.push("\n```\n" + child.textContent + "\n```");
        } else if (tag === "ul" || tag === "ol") {
          var index = 1;
          for (var j = 0; j < child.children.length; j += 1) {
            var item = child.children[j];
            if (item.tagName.toLowerCase() !== "li") {
              continue;
            }
            var marker = tag === "ol" ? String(index) + ". " : "- ";
            lines.push(marker + inline(item));
            index += 1;
          }
          lines.push("");
        } else if (tag === "hr") {
          lines.push("\n---\n");
        } else {
          lines.push(prefix + inline(child));
        }
      }
      return lines;
    }

    return blocks(container, "")
      .join("\n")
      .replace(/\n{3,}/g, "\n\n")
      .trim();
  }

  // ==== Vault unlock / setup UI ===========================================

  var pendingResolvers = [];
  var lastStatus = null;

  function emit(name, detail) {
    window.dispatchEvent(new CustomEvent(name, { detail: detail || {} }));
  }

  function resolvePending(value) {
    var resolvers = pendingResolvers;
    pendingResolvers = [];
    resolvers.forEach(function (resolve) {
      resolve(true);
    });
  }

  function api(path, options) {
    var settings = Object.assign(
      {
        credentials: "same-origin",
        headers: { Accept: "application/json" },
      },
      options || {},
    );
    if (settings.body) {
      settings.headers = Object.assign({}, settings.headers, {
        "Content-Type": "application/json",
      });
    }
    return fetch(path, settings).then(function (response) {
      if (response.status === 401) {
        throw new Error("Your session expired. Sign in again.");
      }
      if (!response.ok) {
        return response.text().then(function () {
          throw new Error("The vault request failed.");
        });
      }
      return response.json();
    });
  }

  function elements() {
    return {
      dialog: document.querySelector("[data-vault-dialog]"),
      title: document.querySelector("[data-vault-title]"),
      copy: document.querySelector("[data-vault-copy]"),
      loading: document.querySelector("[data-vault-loading]"),
      error: document.querySelector("[data-vault-error]"),
      unlock: document.querySelector("[data-vault-unlock]"),
      setup: document.querySelector("[data-vault-setup]"),
      passphrase: document.querySelector("[data-vault-passphrase]"),
      setupPassphrase: document.querySelector("[data-vault-setup-passphrase]"),
      setupConfirm: document.querySelector("[data-vault-setup-confirm]"),
    };
  }

  function showError(message) {
    var ui = elements();
    if (!ui.error) {
      return;
    }
    ui.error.textContent = message;
    ui.error.hidden = false;
  }

  function clearError() {
    var ui = elements();
    if (ui.error) {
      ui.error.textContent = "";
      ui.error.hidden = true;
    }
  }

  function showDialog() {
    var ui = elements();
    if (!ui.dialog) {
      return false;
    }
    if (!ui.dialog.open) {
      ui.dialog.showModal();
    }
    return true;
  }

  function hideDialog() {
    var ui = elements();
    if (ui.dialog && ui.dialog.open) {
      ui.dialog.close();
    }
  }

  function showUnlockForm() {
    var ui = elements();
    if (!ui.dialog) {
      return;
    }
    showDialog();
    if (ui.loading) {
      ui.loading.hidden = true;
    }
    if (ui.title) {
      ui.title.textContent = "Unlock your journal";
    }
    if (ui.copy) {
      ui.copy.textContent =
        "Your entries are ciphertext on the server. Enter your vault passphrase to derive the key in this browser.";
    }
    if (ui.setup) {
      ui.setup.hidden = true;
    }
    if (ui.unlock) {
      ui.unlock.hidden = false;
    }
    clearError();
    if (ui.passphrase) {
      ui.passphrase.value = "";
      window.setTimeout(function () {
        ui.passphrase.focus();
      }, 30);
    }
  }

  function showSetupForm() {
    var ui = elements();
    if (!ui.dialog) {
      return;
    }
    showDialog();
    if (ui.loading) {
      ui.loading.hidden = true;
    }
    if (ui.title) {
      ui.title.textContent = "Set up your encrypted journal";
    }
    if (ui.copy) {
      ui.copy.textContent =
        "This account has no vault yet. Choose a vault passphrase that is different from your login password.";
    }
    if (ui.unlock) {
      ui.unlock.hidden = true;
    }
    if (ui.setup) {
      ui.setup.hidden = false;
    }
    clearError();
  }

  async function loadStatus() {
    var status = await api("/api/vault");
    lastStatus = status;
    if (status.configured) {
      showUnlockForm();
    } else {
      showSetupForm();
    }
    return status;
  }

  async function finishUnlock(rawKey, migrated) {
    rememberRawKey(rawKey);
    hideDialog();
    emit("prefill:vault-unlocked", { migrated: migrated || 0 });
    resolvePending();
  }

  async function migrateLegacyEntries() {
    var response = await fetch("/api/journal/legacy", {
      credentials: "same-origin",
      headers: { Accept: "application/json" },
    });
    if (!response.ok) {
      return 0;
    }
    var entries = await response.json();
    if (!entries.length) {
      return 0;
    }
    var encrypted = [];
    for (var i = 0; i < entries.length; i += 1) {
      var entry = entries[i];
      encrypted.push({
        id: entry.id,
        title: await encryptField("title", entry.title),
        content: await encryptField("content", PrefillCrypto.sanitizeHtml(entry.content)),
      });
    }
    var saved = await fetch("/api/journal/legacy", {
      method: "POST",
      credentials: "same-origin",
      headers: {
        Accept: "application/json",
        "Content-Type": "application/json",
      },
      body: JSON.stringify(encrypted),
    });
    if (!saved.ok) {
      throw new Error("Legacy entries could not be encrypted.");
    }
    var result = await saved.json();
    return result.encrypted || 0;
  }

  async function unlockWith(passphrase) {
    var status = lastStatus || (await loadStatus());
    if (!status.configured) {
      throw new Error("Vault is not configured.");
    }
    var rawKey = await unwrapRawKey(
      passphrase,
      status.salt,
      status.iterations,
      status.iv,
      status.wrapped,
    );
    rememberRawKey(rawKey);
    var migrated = 0;
    try {
      migrated = await migrateLegacyEntries();
    } catch (error) {
      // The journal is still usable for encrypted entries. Leave legacy
      // plaintext untouched and surface the failure.
      showError(error.message);
    }
    await finishUnlock(rawKey, migrated);
    if (migrated > 0) {
      window.location.reload();
    }
  }

  async function setupWith(passphrase) {
    var created = await createWrappedKey(passphrase);
    var response = await fetch("/api/vault/setup", {
      method: "POST",
      credentials: "same-origin",
      headers: {
        Accept: "application/json",
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        salt: created.salt,
        iterations: created.iterations,
        iv: created.iv,
        wrapped: created.wrapped,
      }),
    });
    if (!response.ok) {
      throw new Error("The vault could not be created.");
    }
    rememberRawKey(created.rawKey);
    lastStatus = { configured: true };
    var migrated = 0;
    try {
      migrated = await migrateLegacyEntries();
    } catch (error) {
      showError(error.message);
    }
    await finishUnlock(created.rawKey, migrated);
    if (migrated > 0) {
      window.location.reload();
    }
  }

  async function requestUnlock() {
    if (await hasKey()) {
      return true;
    }
    if (!showDialog()) {
      return false;
    }
    if (!lastStatus) {
      try {
        await loadStatus();
      } catch (error) {
        showError(error.message);
      }
    } else if (lastStatus.configured) {
      showUnlockForm();
    } else {
      showSetupForm();
    }
    return new Promise(function (resolve) {
      pendingResolvers.push(resolve);
    });
  }

  function lock() {
    forgetKey();
    lastStatus = null;
    emit("prefill:vault-locked");
  }

  async function rewrap(newPassphrase) {
    var raw = storedRawKey();
    if (!raw) {
      throw new Error("Unlock the journal before changing its passphrase.");
    }
    var created = await wrapRawKey(newPassphrase, raw);
    var response = await fetch("/api/vault/rewrap", {
      method: "POST",
      credentials: "same-origin",
      headers: {
        Accept: "application/json",
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        salt: created.salt,
        iterations: created.iterations,
        iv: created.iv,
        wrapped: created.wrapped,
      }),
    });
    if (!response.ok) {
      throw new Error("The vault passphrase could not be changed.");
    }
    lastStatus = null;
    return true;
  }

  function bindUi() {
    var ui = elements();
    if (!ui.dialog) {
      return;
    }

    // Escape (the dialog "cancel" event) must settle a media upload instead
    // of leaving it waiting forever for an unlock that never happened.
    ui.dialog.addEventListener("cancel", function () {
      if (!storedRawKey()) {
        resolvePending(false);
      }
    });

    if (ui.unlock) {
      ui.unlock.addEventListener("submit", async function (event) {
        event.preventDefault();
        clearError();
        var submit = ui.unlock.querySelector("button[type=submit]");
        if (submit) {
          submit.disabled = true;
        }
        try {
          var passphrase = ui.passphrase ? ui.passphrase.value : "";
          if (!passphrase) {
            throw new Error("Enter your vault passphrase.");
          }
          await unlockWith(passphrase);
        } catch (error) {
          showError("That passphrase did not unlock this journal.");
        } finally {
          if (submit) {
            submit.disabled = false;
          }
        }
      });
    }

    if (ui.setup) {
      ui.setup.addEventListener("submit", async function (event) {
        event.preventDefault();
        clearError();
        var passphrase = ui.setupPassphrase ? ui.setupPassphrase.value : "";
        var confirmation = ui.setupConfirm ? ui.setupConfirm.value : "";
        if (passphrase.length < 8) {
          showError("Use at least 8 characters for the vault passphrase.");
          return;
        }
        if (passphrase !== confirmation) {
          showError("The two vault passphrases do not match.");
          return;
        }
        var submit = ui.setup.querySelector("button[type=submit]");
        if (submit) {
          submit.disabled = true;
        }
        try {
          await setupWith(passphrase);
        } catch (error) {
          showError(error.message);
        } finally {
          if (submit) {
            submit.disabled = false;
          }
        }
      });
    }
  }

  async function init() {
    bindUi();
    if (document.body.dataset.signedIn !== "true") {
      return;
    }
    var ui = elements();
    if (await hasKey()) {
      if (ui.loading) {
        ui.loading.hidden = true;
      }
      emit("prefill:vault-unlocked");
      return;
    }
    try {
      await loadStatus();
    } catch (error) {
      showError(error.message);
      showDialog();
    }
  }

  window.PrefillCrypto = {
    DEFAULT_ITERATIONS: DEFAULT_ITERATIONS,
    bytesToBase64: bytesToBase64,
    base64ToBytes: base64ToBytes,
    createWrappedKey: createWrappedKey,
    wrapRawKey: wrapRawKey,
    unwrapRawKey: unwrapRawKey,
    encryptField: encryptField,
    decryptField: decryptField,
    encryptBytes: encryptBytes,
    decryptBytes: decryptBytes,
    MEDIA_OVERHEAD: MEDIA_OVERHEAD,
    sanitizeHtml: sanitizeHtml,
    plainText: plainText,
    wordCount: wordCount,
    mediaCounts: mediaCounts,
    mediaSummary: mediaSummary,
    escapeHtml: escapeHtml,
    htmlToMarkdown: htmlToMarkdown,
    hasKey: hasKey,
    lock: lock,
    rewrap: rewrap,
    requestUnlock: requestUnlock,
    migrateLegacyEntries: migrateLegacyEntries,
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init, { once: true });
  } else {
    init();
  }
})();
