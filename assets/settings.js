(function () {
  "use strict";

  function crypto() {
    return window.PrefillCrypto;
  }

  function storageGet(key) {
    try {
      return window.localStorage.getItem(key);
    } catch (error) {
      return null;
    }
  }

  function storageSet(key, value) {
    try {
      window.localStorage.setItem(key, value);
    } catch (error) {
      /* Preferences are a nicety, not a requirement. */
    }
  }

  function setStatus(message) {
    var status = document.querySelector("[data-export-status]");
    if (status) {
      status.textContent = message;
      status.hidden = false;
    }
  }

  function ensureUnlocked() {
    return crypto()
      .hasKey()
      .then(function (unlocked) {
        if (unlocked) {
          return true;
        }
        crypto().requestUnlock();
        return new Promise(function (resolve) {
          window.addEventListener(
            "prefill:vault-unlocked",
            function () {
              resolve(true);
            },
            { once: true },
          );
        });
      });
  }

  async function collect() {
    if (!window.PrefillJournal) {
      throw new Error("The journal scripts did not load.");
    }
    await ensureUnlocked();
    var entries = await window.PrefillJournal.decryptAll();
    if (!entries) {
      throw new Error("Unlock the journal before exporting.");
    }
    return entries;
  }

  function stamp() {
    var now = new Date();
    var month = String(now.getMonth() + 1).padStart(2, "0");
    var day = String(now.getDate()).padStart(2, "0");
    return now.getFullYear() + "-" + month + "-" + day;
  }

  function download(filename, mime, text) {
    var blob = new Blob([text], { type: mime + ";charset=utf-8" });
    var url = URL.createObjectURL(blob);
    var link = document.createElement("a");
    link.href = url;
    link.download = filename;
    document.body.appendChild(link);
    link.click();
    link.remove();
    window.setTimeout(function () {
      URL.revokeObjectURL(url);
    }, 1000);
  }

  function entryDate(timestamp) {
    return new Date(timestamp * 1000).toLocaleString(undefined, {
      month: "long",
      day: "numeric",
      year: "numeric",
      hour: "numeric",
      minute: "2-digit",
    });
  }

  function markdown(entries) {
    var lines = [
      "# Prefill Journal",
      "",
      "Exported " +
        new Date().toLocaleString() +
        " (" +
        entries.length +
        (entries.length === 1 ? " entry)" : " entries)"),
      "",
    ];
    entries.forEach(function (entry) {
      lines.push("## " + entry.title);
      lines.push("");
      lines.push("_" + entryDate(entry.created_at) + "_");
      lines.push("");
      var body = crypto().htmlToMarkdown(entry.content);
      lines.push(body || "_No text in this entry._");
      lines.push("");
      lines.push("---");
      lines.push("");
    });
    return lines.join("\n");
  }

  function htmlDocument(entries, printable) {
    var title = "Prefill Journal export";
    var rows = entries
      .map(function (entry) {
        return (
          '<article class="entry">' +
          "<h2>" +
          crypto().escapeHtml(entry.title) +
          "</h2>" +
          '<p class="date">' +
          crypto().escapeHtml(entryDate(entry.created_at)) +
          "</p>" +
          '<div class="content">' +
          (window.PrefillMedia
            ? window.PrefillMedia.exportHtml(entry.content)
            : crypto().sanitizeHtml(entry.content)) +
          "</div>" +
          "</article>"
        );
      })
      .join("\n");
    return (
      "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">" +
      "<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">" +
      "<title>" +
      crypto().escapeHtml(title) +
      "</title><style>" +
      (printable
        ? "@page{margin:18mm}body{font:15px/1.65 Georgia,serif;color:#111;max-width:720px;margin:0 auto;padding:24px}h2{font-size:1.4rem;margin:1.8em 0 .2em}.date{color:#666;font-size:.85rem}.content{white-space:normal}article{page-break-inside:avoid}hr{border:0;border-top:1px solid #ccc;margin:2em 0}"
        : "body{font:15px/1.65 Georgia,serif;color:#111;max-width:720px;margin:0 auto;padding:48px 24px;background:#f7f3e8}h1,h2{font-family:Arial,sans-serif}.date{color:#666;font-size:.85rem}article{padding:24px 0;border-bottom:1px solid #ddd}.content img{max-width:100%}") +
      "</style></head><body><h1>" +
      crypto().escapeHtml(title) +
      "</h1><p class=\"date\">Exported " +
      crypto().escapeHtml(new Date().toLocaleString()) +
      "</p>" +
      rows +
      "</body></html>"
    );
  }

  function jsonDocument(entries) {
    return JSON.stringify(
      {
        format: "prefill-journal-v1",
        exported_at: new Date().toISOString(),
        entries: entries.map(function (entry) {
          return {
            id: entry.id,
            title: entry.title,
            created_at: new Date(entry.created_at * 1000).toISOString(),
            content_html: entry.content,
            content_text: crypto().plainText(entry.content),
            media: window.PrefillMedia
              ? window.PrefillMedia.list(entry.content)
              : [],
            encrypted: entry.encrypted,
          };
        }),
      },
      null,
      2,
    );
  }

  async function exportAs(kind) {
    var buttons = document.querySelectorAll("[data-export]");
    buttons.forEach(function (button) {
      button.disabled = true;
    });
    setStatus("Decrypting in this browser…");
    try {
      var entries = await collect();
      var filename = "prefill-journal-" + stamp();
      if (kind === "md") {
        download(filename + ".md", "text/markdown", markdown(entries));
        setStatus("Markdown export downloaded.");
      } else if (kind === "html") {
        download(
          filename + ".html",
          "text/html",
          htmlDocument(entries, false),
        );
        setStatus("HTML export downloaded.");
      } else if (kind === "json") {
        download(
          filename + ".json",
          "application/json",
          jsonDocument(entries),
        );
        setStatus("JSON export downloaded.");
      } else if (kind === "pdf") {
        var win = window.open("", "_blank");
        if (!win) {
          setStatus("Allow pop-ups to open the PDF print view.");
        } else {
          win.document.open();
          win.document.write(htmlDocument(entries, true));
          win.document.close();
          win.focus();
          window.setTimeout(function () {
            win.print();
          }, 250);
          setStatus("Use the print dialog to save as PDF.");
        }
      }
    } catch (error) {
      setStatus(error.message || "The export failed.");
    } finally {
      buttons.forEach(function (button) {
        button.disabled = false;
      });
    }
  }

  function bindSettingsDialog() {
    var dialog = document.querySelector("[data-settings-dialog]");
    if (!dialog) {
      return;
    }
    document.querySelectorAll("[data-open-settings]").forEach(function (link) {
      link.addEventListener("click", function (event) {
        event.preventDefault();
        if (!dialog.open) {
          dialog.showModal();
        }
      });
    });
    var close = dialog.querySelector("[data-settings-close]");
    if (close) {
      close.addEventListener("click", function () {
        dialog.close();
      });
    }
    dialog.addEventListener("click", function (event) {
      if (event.target === dialog) {
        dialog.close();
      }
    });
  }

  function bindTabs() {
    var tabs = document.querySelectorAll("[data-settings-tab]");
    tabs.forEach(function (tab) {
      tab.addEventListener("click", function () {
        var name = tab.dataset.settingsTab;
        var scope = tab.closest("[data-settings]") || document;
        scope.querySelectorAll("[data-settings-tab]").forEach(function (item) {
          var active = item === tab;
          item.classList.toggle("settings-tab--active", active);
          item.setAttribute("aria-selected", active ? "true" : "false");
        });
        scope.querySelectorAll("[data-settings-panel]").forEach(function (panel) {
          panel.hidden = panel.dataset.settingsPanel !== name;
        });
      });
    });
  }

  function applyTheme(theme) {
    document.documentElement.dataset.theme = theme;
    storageSet("prefill.theme", theme);
    document.querySelectorAll("[data-pref-theme]").forEach(function (button) {
      button.classList.toggle(
        "pref-card--active",
        button.dataset.prefTheme === theme,
      );
    });
  }

  function syncPreferences() {
    var theme = storageGet("prefill.theme") || "midnight";
    var font = storageGet("prefill.font") || "instrument";
    var size = storageGet("prefill.size") || "regular";
    var timezone = storageGet("prefill.timezone") || "auto";

    document.querySelectorAll("[data-pref-theme]").forEach(function (button) {
      button.classList.toggle(
        "pref-card--active",
        button.dataset.prefTheme === theme,
      );
      button.addEventListener("click", function () {
        applyTheme(button.dataset.prefTheme);
      });
    });

    var fontSelect = document.querySelector("[data-pref-font]");
    if (fontSelect) {
      fontSelect.value = font;
      fontSelect.addEventListener("change", function () {
        document.documentElement.dataset.font = fontSelect.value;
        storageSet("prefill.font", fontSelect.value);
      });
    }

    var sizeSelect = document.querySelector("[data-pref-size]");
    if (sizeSelect) {
      sizeSelect.value = size;
      sizeSelect.addEventListener("change", function () {
        document.documentElement.dataset.size = sizeSelect.value;
        storageSet("prefill.size", sizeSelect.value);
      });
    }

    var timezoneSelect = document.querySelector("[data-pref-timezone]");
    if (timezoneSelect) {
      timezoneSelect.value = timezone;
      timezoneSelect.addEventListener("change", function () {
        var value = timezoneSelect.value;
        storageSet("prefill.timezone", value);
        var offset =
          value === "utc" ? 0 : -new Date().getTimezoneOffset();
        document.cookie =
          "tz_offset=" +
          String(offset) +
          "; path=/; SameSite=Lax; max-age=31536000";
        window.location.reload();
      });
    }
  }

  async function updateVaultStatus() {
    var status = document.querySelector("[data-vault-status]");
    if (!status) {
      return;
    }
    var unlocked = await crypto().hasKey();
    try {
      var response = await fetch("/api/vault", {
        credentials: "same-origin",
        headers: { Accept: "application/json" },
      });
      if (response.ok) {
        var payload = await response.json();
        if (!payload.configured) {
          status.textContent = "Vault not set up";
          status.className = "tag tag--warning";
          return;
        }
      }
    } catch (error) {
      /* Keep the last known label. */
    }
    status.textContent = unlocked ? "Unlocked" : "Locked";
    status.className = unlocked ? "tag tag--success" : "tag tag--warning";
  }

  function bindVault() {
    var lock = document.querySelector("[data-vault-lock]");
    if (lock) {
      lock.addEventListener("click", function () {
        crypto().lock();
        window.location.reload();
      });
    }

    var form = document.querySelector("[data-vault-rewrap]");
    if (!form) {
      return;
    }
    var error = form.querySelector("[data-vault-rewrap-error]");
    var success = form.querySelector("[data-vault-rewrap-success]");
    form.addEventListener("submit", async function (event) {
      event.preventDefault();
      if (error) {
        error.hidden = true;
      }
      if (success) {
        success.hidden = true;
      }
      var passphrase = form.querySelector("[data-vault-new-passphrase]");
      var confirmation = form.querySelector("[data-vault-new-confirm]");
      var value = passphrase ? passphrase.value : "";
      if (value.length < 8) {
        if (error) {
          error.textContent = "Use at least 8 characters.";
          error.hidden = false;
        }
        return;
      }
      if (value !== (confirmation ? confirmation.value : "")) {
        if (error) {
          error.textContent = "The two passphrases do not match.";
          error.hidden = false;
        }
        return;
      }
      try {
        await ensureUnlocked();
        await crypto().rewrap(value);
        if (passphrase) {
          passphrase.value = "";
        }
        if (confirmation) {
          confirmation.value = "";
        }
        if (success) {
          success.textContent = "Vault passphrase changed.";
          success.hidden = false;
        }
      } catch (err) {
        if (error) {
          error.textContent = err.message || "The passphrase could not be changed.";
          error.hidden = false;
        }
      }
    });
  }

  function bindExports() {
    document.querySelectorAll("[data-export]").forEach(function (button) {
      button.addEventListener("click", function () {
        exportAs(button.dataset.export);
      });
    });
  }

  function bindDeleteAccount() {
    var form = document.querySelector("[data-delete-account]");
    if (!form) {
      return;
    }
    form.addEventListener("submit", function (event) {
      if (
        !window.confirm(
          "Delete this account and every encrypted entry? This cannot be undone.",
        )
      ) {
        event.preventDefault();
      }
    });
  }

  function init() {
    if (!window.PrefillCrypto) {
      return;
    }
    bindSettingsDialog();
    bindTabs();
    syncPreferences();
    bindVault();
    bindExports();
    bindDeleteAccount();
    updateVaultStatus();
    window.addEventListener("prefill:vault-unlocked", updateVaultStatus);
    window.addEventListener("prefill:vault-locked", updateVaultStatus);
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init, { once: true });
  } else {
    init();
  }
})();
