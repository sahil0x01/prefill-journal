(function () {
  "use strict";

  function showError(message) {
    var form = document.querySelector("#entry-form");
    if (!form) {
      return;
    }
    var box = form.querySelector("[data-editor-error]");
    if (!box) {
      box = document.createElement("p");
      box.className = "flash flash--error";
      box.setAttribute("data-editor-error", "");
      form.prepend(box);
    }
    box.textContent = message;
    box.hidden = false;
  }

  function clearError() {
    var box = document.querySelector("[data-editor-error]");
    if (box) {
      box.hidden = true;
      box.textContent = "";
    }
  }

  var CIPHER_GLYPHS =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  var SCRAMBLE_MS = 720;
  var SCRAMBLE_HOLD_MS = 140;
  var BODY_LINE_CHARS = 64;
  var BODY_LINE_LIMIT = 7;

  function reducedMotion() {
    return (
      window.matchMedia &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    );
  }

  function nextFrame() {
    return new Promise(function (resolve) {
      window.requestAnimationFrame(function () {
        window.requestAnimationFrame(resolve);
      });
    });
  }

  function cipherGlyph() {
    return CIPHER_GLYPHS.charAt(
      Math.floor(Math.random() * CIPHER_GLYPHS.length),
    );
  }

  function scrambleText(text, budget) {
    var converted = Math.min(text.length, Math.max(0, budget));
    var output = "";
    for (var i = 0; i < converted; i += 1) {
      var character = text.charAt(i);
      output += /\s/.test(character) ? character : cipherGlyph();
    }
    return output + text.slice(converted);
  }

  function wrapLines(input) {
    var text = String(input || "")
      .replace(/\s+/g, " ")
      .trim();
    if (!text) {
      return [];
    }
    var lines = [];
    var line = "";
    text
      .slice(0, 900)
      .split(" ")
      .forEach(function (word) {
        if (line && line.length + word.length + 1 > BODY_LINE_CHARS) {
          lines.push(line);
          line = word;
        } else {
          line = line ? line + " " + word : word;
        }
      });
    if (line) {
      lines.push(line);
    }
    return lines.slice(0, BODY_LINE_LIMIT);
  }

  function startEncryptionFx(card, title, html) {
    if (!card || reducedMotion()) {
      return null;
    }
    var titleText = String(title || "").trim() || "Untitled page";
    var lineTexts = wrapLines(window.PrefillCrypto.plainText(html));
    if (!lineTexts.length) {
      lineTexts = ["No body text in this page yet."];
    }

    var overlay = document.createElement("div");
    overlay.className = "encrypt-fx";
    overlay.setAttribute("aria-hidden", "true");
    overlay.setAttribute("data-encrypt-fx", "");

    var head = document.createElement("div");
    head.className = "encrypt-fx__head";
    var label = document.createElement("span");
    label.className = "encrypt-fx__label";
    var mark = document.createElement("span");
    mark.className = "encrypt-fx__mark";
    var labelText = document.createTextNode("Encrypting in this browser");
    label.appendChild(mark);
    label.appendChild(labelText);
    var algorithm = document.createElement("span");
    algorithm.className = "mono muted";
    algorithm.textContent = "AES-256-GCM";
    head.appendChild(label);
    head.appendChild(algorithm);

    var titleElement = document.createElement("p");
    titleElement.className = "encrypt-fx__title";
    titleElement.textContent = titleText;

    var body = document.createElement("div");
    body.className = "encrypt-fx__body";
    var lineElements = lineTexts.map(function (text) {
      var line = document.createElement("div");
      line.className = "encrypt-fx__line";
      line.textContent = text;
      body.appendChild(line);
      return line;
    });

    var foot = document.createElement("div");
    foot.className = "encrypt-fx__foot";
    var note = document.createElement("span");
    note.className = "mono muted";
    note.textContent = "Plaintext stays in this tab";
    var percent = document.createElement("span");
    percent.className = "mono";
    percent.textContent = "0%";
    foot.appendChild(note);
    foot.appendChild(percent);

    var bar = document.createElement("div");
    bar.className = "encrypt-fx__bar";
    var barFill = document.createElement("span");
    bar.appendChild(barFill);

    overlay.appendChild(head);
    overlay.appendChild(titleElement);
    overlay.appendChild(body);
    overlay.appendChild(foot);
    overlay.appendChild(bar);
    card.appendChild(overlay);

    var status = document.createElement("span");
    status.className = "sr-only";
    status.setAttribute("role", "status");
    status.textContent = "Encrypting this entry in your browser.";
    card.appendChild(status);

    var total = titleText.length;
    lineTexts.forEach(function (text) {
      total += text.length;
    });

    var cancelled = false;
    var start = 0;
    var done = new Promise(function (resolve) {
      function finish() {
        overlay.classList.add("is-complete");
        labelText.textContent = "Encrypted";
        percent.textContent = "100%";
        barFill.style.width = "100%";
        status.textContent = "Entry encrypted.";
        window.setTimeout(resolve, SCRAMBLE_HOLD_MS);
      }

      function tick(now) {
        if (cancelled) {
          resolve();
          return;
        }
        if (!start) {
          start = now;
        }
        var elapsed = Math.min(1, (now - start) / SCRAMBLE_MS);
        var eased = 1 - Math.pow(1 - elapsed, 2);
        var budget = Math.floor(eased * total);
        titleElement.textContent = scrambleText(titleText, budget);
        budget -= titleText.length;
        for (var i = 0; i < lineElements.length; i += 1) {
          lineElements[i].textContent = scrambleText(lineTexts[i], budget);
          budget -= lineTexts[i].length;
        }
        percent.textContent = Math.floor(eased * 100) + "%";
        barFill.style.width = eased * 100 + "%";
        if (elapsed < 1) {
          window.requestAnimationFrame(tick);
        } else {
          finish();
        }
      }

      window.requestAnimationFrame(tick);
    });

    return {
      done: done,
      cancel: function () {
        cancelled = true;
        if (overlay.parentNode) {
          overlay.parentNode.removeChild(overlay);
        }
        if (status.parentNode) {
          status.parentNode.removeChild(status);
        }
      },
    };
  }

  function markEditorLoading(titleInput, element) {
    var card = element.closest(".editor-card");
    if (card) {
      card.setAttribute("aria-busy", "true");
    }
    var wordsLabel = document.querySelector("#editor-words");
    if (wordsLabel) {
      wordsLabel.classList.add("skeleton-text", "skeleton-text--inline");
      wordsLabel.textContent = "";
    }
    if (titleInput && titleInput.dataset.cipherValue) {
      titleInput.disabled = true;
      var field = titleInput.closest(".field--title");
      if (field) {
        field.classList.add("is-loading");
        var titleBar = document.createElement("span");
        titleBar.className = "skeleton-line skeleton-line--title-input";
        titleBar.setAttribute("aria-hidden", "true");
        titleBar.setAttribute("data-editor-skeleton", "");
        field.appendChild(titleBar);
      }
    }
    if (element.dataset.cipherContent) {
      element.innerHTML = "";
      var stack = document.createElement("div");
      stack.className = "skeleton-stack skeleton-stack--editor";
      stack.setAttribute("aria-hidden", "true");
      stack.setAttribute("data-editor-skeleton", "");
      for (var i = 0; i < 7; i += 1) {
        var line = document.createElement("span");
        line.className = "skeleton-line skeleton-line--editor";
        stack.appendChild(line);
      }
      element.appendChild(stack);
    }
  }

  function clearEditorLoading(titleInput, element) {
    var card = element.closest(".editor-card");
    if (card) {
      card.removeAttribute("aria-busy");
    }
    if (titleInput) {
      titleInput.disabled = false;
      var field = titleInput.closest(".field--title");
      if (field) {
        field.classList.remove("is-loading");
        field
          .querySelectorAll("[data-editor-skeleton]")
          .forEach(function (node) {
            node.remove();
          });
      }
    }
    element
      .querySelectorAll("[data-editor-skeleton]")
      .forEach(function (node) {
        node.remove();
      });
  }

  function showWordCount(label, html) {
    if (!label) {
      return;
    }
    var words = window.PrefillCrypto.wordCount(html);
    label.textContent = words + (words === 1 ? " word" : " words");
  }

  async function waitForVault() {
    if (await window.PrefillCrypto.hasKey()) {
      return true;
    }
    window.PrefillCrypto.requestUnlock();
    return new Promise(function (resolve) {
      window.addEventListener(
        "prefill:vault-unlocked",
        function () {
          resolve(true);
        },
        { once: true },
      );
    });
  }

  async function initEditor() {
    var element = document.querySelector("#editor");
    var form = document.querySelector("#entry-form");
    if (!element || !form || !window.Tiptap || !window.PrefillCrypto) {
      return;
    }

    var titleInput = document.querySelector("#entry-title");
    var wordsLabel = document.querySelector("#editor-words");
    var hasEncryptedFields =
      (titleInput && titleInput.dataset.cipherValue) ||
      element.dataset.cipherContent;

    // Keep the unlock prompt readable until the vault is actually open.
    await waitForVault();
    if (hasEncryptedFields) {
      markEditorLoading(titleInput, element);
      await nextFrame();
    }

    var decryptionFailed = false;
    if (titleInput && titleInput.dataset.cipherValue) {
      try {
        titleInput.value = await window.PrefillCrypto.decryptField(
          "title",
          titleInput.dataset.cipherValue,
        );
      } catch (error) {
        decryptionFailed = true;
        showError("This title could not be decrypted.");
      }
    }

    var initialContent = "";
    if (element.dataset.cipherContent) {
      try {
        initialContent = window.PrefillCrypto.sanitizeHtml(
          await window.PrefillCrypto.decryptField(
            "content",
            element.dataset.cipherContent,
          ),
        );
      } catch (error) {
        decryptionFailed = true;
        showError("This entry could not be decrypted.");
      }
    } else if (element.dataset.content) {
      initialContent = window.PrefillCrypto.sanitizeHtml(element.dataset.content);
    }
    if (hasEncryptedFields) {
      clearEditorLoading(titleInput, element);
      if (wordsLabel) {
        wordsLabel.classList.remove("skeleton-text", "skeleton-text--inline");
      }
    }
    element.innerHTML = "";
    element.removeAttribute("data-encrypted-placeholder");

    var editor = new window.Tiptap.Editor({
      element: element,
      extensions: [window.Tiptap.StarterKit],
      content: initialContent,
      editorProps: {
        attributes: {
          class: "tiptap",
          "aria-label": "Entry body",
        },
      },
      onUpdate: function () {
        showWordCount(wordsLabel, editor.getHTML());
      },
    });

    element.dataset.ready = "1";
    showWordCount(wordsLabel, editor.getHTML());

    var toolbar = document.querySelector(".editor-toolbar");
    if (toolbar) {
      toolbar.querySelectorAll("[data-editor-command]").forEach(function (button) {
        // Keep the caret in the document while a toolbar button is pressed.
        button.addEventListener("mousedown", function (event) {
          event.preventDefault();
        });
        button.addEventListener("click", function () {
          var command = button.dataset.editorCommand;
          if (!command || !editor.commands[command]) {
            return;
          }
          if (command === "toggleHeading") {
            editor.commands.toggleHeading({
              level: Number(button.dataset.level || 2),
            });
          } else if (command === "undo" || command === "redo") {
            editor.commands[command]();
          } else {
            editor.commands[command]();
          }
          if (button.hasAttribute("aria-pressed")) {
            button.setAttribute(
              "aria-pressed",
              editor.isActive(command.replace("toggle", "").toLowerCase())
                ? "true"
                : "false",
            );
          }
          editor.commands.focus();
        });
      });
    }

    var submitting = false;
    form.addEventListener("submit", async function (event) {
      event.preventDefault();
      if (submitting) {
        return;
      }
      clearError();

      if (decryptionFailed) {
        showError(
          "This entry could not be decrypted. Reload the page and unlock with the right vault passphrase before saving.",
        );
        return;
      }

      if (!(await window.PrefillCrypto.hasKey())) {
        window.PrefillCrypto.requestUnlock();
        showError("Unlock the journal before saving.");
        return;
      }

      var title = titleInput ? titleInput.value.trim() : "";
      if (!title) {
        showError("Give this entry a title before saving.");
        if (titleInput) {
          titleInput.focus();
        }
        return;
      }
      if (title.length > 200) {
        showError("Keep the title under 200 characters.");
        return;
      }

      var html = window.PrefillCrypto.sanitizeHtml(editor.getHTML());
      if (window.PrefillCrypto.plainText(html).length > 100000) {
        showError("This entry is too long. Keep it under 100,000 characters.");
        return;
      }

      var contentInput = document.querySelector("#content-input");
      var encryptedInput = form.querySelector('input[name="encrypted"]');
      if (!contentInput || !encryptedInput) {
        showError("The editor form is incomplete. Reload the page.");
        return;
      }

      var saveButton = document.querySelector('button[form="entry-form"]');
      var saveLabel = saveButton ? saveButton.textContent : "";
      var editorCard = form.querySelector(".editor-card");
      submitting = true;
      form.setAttribute("aria-busy", "true");
      if (saveButton) {
        saveButton.disabled = true;
        saveButton.textContent = "Encrypting…";
      }

      var encryptionFx = null;
      try {
        var encryption = Promise.all([
          window.PrefillCrypto.encryptField("title", title),
          window.PrefillCrypto.encryptField("content", html),
        ]);
        encryptionFx = startEncryptionFx(editorCard, title, html);
        var ciphers = await encryption;
        if (encryptionFx) {
          await encryptionFx.done;
        }
        if (titleInput) {
          titleInput.value = ciphers[0];
        }
        contentInput.value = ciphers[1];
        encryptedInput.value = "1";
        HTMLFormElement.prototype.submit.call(form);
      } catch (error) {
        submitting = false;
        form.removeAttribute("aria-busy");
        if (saveButton) {
          saveButton.disabled = false;
          saveButton.textContent = saveLabel;
        }
        if (encryptionFx) {
          encryptionFx.cancel();
        }
        showError(error.message || "The entry could not be encrypted.");
      }
    });
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", initEditor, { once: true });
  } else {
    initEditor();
  }
})();
