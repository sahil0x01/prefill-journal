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

  function startEncryptionFx(card, title, html, encryption) {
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
    var timelineDone = false;
    var encryptionDone = false;
    var finished = false;
    var start = 0;
    var fallback = 0;
    var resolveDone;
    var done = new Promise(function (resolve) {
      resolveDone = resolve;
    });

    function complete() {
      if (cancelled || finished) {
        return;
      }
      finished = true;
      window.clearTimeout(fallback);
      overlay.classList.add("is-complete");
      labelText.textContent = "Encrypted";
      percent.textContent = "100%";
      barFill.style.width = "100%";
      status.textContent = "Entry encrypted.";
      window.setTimeout(resolveDone, SCRAMBLE_HOLD_MS);
    }

    function maybeComplete() {
      if (timelineDone && encryptionDone) {
        complete();
      }
    }

    // The label must not say "Encrypted" until Web Crypto has resolved.
    encryption.then(
      function () {
        encryptionDone = true;
        maybeComplete();
      },
      function () {
        // The save handler cancels the overlay and shows the encryption error.
      },
    );

    function tick(now) {
      if (cancelled || timelineDone) {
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
      var shown = encryptionDone ? 100 : Math.min(95, Math.floor(eased * 100));
      percent.textContent = shown + "%";
      barFill.style.width = shown + "%";
      if (elapsed < 1) {
        window.requestAnimationFrame(tick);
      } else {
        timelineDone = true;
        maybeComplete();
      }
    }

    // A hidden tab throttles rAF; a timer keeps the save from waiting forever.
    fallback = window.setTimeout(function () {
      if (cancelled || timelineDone) {
        return;
      }
      timelineDone = true;
      percent.textContent = encryptionDone ? "100%" : "95%";
      barFill.style.width = encryptionDone ? "100%" : "95%";
      maybeComplete();
    }, SCRAMBLE_MS + SCRAMBLE_HOLD_MS);

    window.requestAnimationFrame(tick);

    return {
      done: done,
      cancel: function () {
        cancelled = true;
        window.clearTimeout(fallback);
        if (overlay.parentNode) {
          overlay.parentNode.removeChild(overlay);
        }
        if (status.parentNode) {
          status.parentNode.removeChild(status);
        }
        resolveDone();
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

    var dialog = document.querySelector("[data-vault-dialog]");
    return new Promise(function (resolve) {
      var settled = false;

      function settle(unlocked) {
        if (settled) {
          return;
        }
        settled = true;
        window.removeEventListener("prefill:vault-unlocked", onUnlock);
        if (dialog) {
          dialog.removeEventListener("close", onClose);
        }
        resolve(unlocked);
      }

      function onUnlock() {
        settle(true);
      }

      function onClose() {
        window.PrefillCrypto.hasKey().then(settle, function () {
          settle(false);
        });
      }

      window.addEventListener("prefill:vault-unlocked", onUnlock);
      if (dialog) {
        dialog.addEventListener("close", onClose);
      }
      window.PrefillCrypto.requestUnlock().then(function (opened) {
        if (!opened) {
          settle(false);
        }
      });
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
    var unlocked = await waitForVault();
    if (!unlocked) {
      var saveButton = document.querySelector('button[form="entry-form"]');
      if (saveButton) {
        saveButton.disabled = true;
      }
      if (titleInput) {
        titleInput.disabled = true;
      }
      showError(
        "Unlock the journal to edit this entry. Reload this page when you are ready.",
      );
      return;
    }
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

    var mediaNode = null;
    if (window.Tiptap.Node) {
      mediaNode = window.Tiptap.Node.create({
        name: "prefillMedia",
        group: "block",
        atom: true,
        selectable: true,
        addAttributes: function () {
          return {
            id: {
              default: null,
              parseHTML: function (node) {
                return node.getAttribute("data-media-id");
              },
              renderHTML: function (attributes) {
                return attributes.id
                  ? { "data-media-id": String(attributes.id) }
                  : {};
              },
            },
            kind: {
              default: "image",
              parseHTML: function (node) {
                return node.getAttribute("data-media-kind") || "image";
              },
              renderHTML: function (attributes) {
                return {
                  "data-media-kind":
                    attributes.kind === "video" || attributes.kind === "audio"
                      ? attributes.kind
                      : "image",
                };
              },
            },
          };
        },
        parseHTML: function () {
          return [
            {
              tag: "div[data-media-id]",
              getAttrs: function (node) {
                var id = node.getAttribute("data-media-id") || "";
                var kind = node.getAttribute("data-media-kind") || "";
                if (
                  !/^[1-9][0-9]{0,19}$/.test(id) ||
                  !/^(image|video|audio)$/.test(kind)
                ) {
                  return false;
                }
                return { id: id, kind: kind };
              },
            },
          ];
        },
        renderHTML: function (properties) {
          return [
            "div",
            {
              "data-media-id": String(properties.node.attrs.id),
              "data-media-kind": properties.node.attrs.kind || "image",
            },
          ];
        },
        addNodeView: function () {
          return function (properties) {
            var dom = document.createElement("div");
            dom.className = "media-node";
            dom.setAttribute("contenteditable", "false");
            var view = window.PrefillMedia.attach(
              dom,
              properties.node.attrs.id,
              properties.node.attrs.kind,
              {
                editable: true,
                onRemove: function () {
                  var position =
                    typeof properties.getPos === "function"
                      ? properties.getPos()
                      : null;
                  if (typeof position === "number") {
                    properties.editor
                      .chain()
                      .focus()
                      .deleteRange({
                        from: position,
                        to: position + properties.node.nodeSize,
                      })
                      .run();
                  }
                },
              },
            );
            return {
              dom: dom,
              destroy: function () {
                view.destroy();
              },
            };
          };
        },
      });
    }

    var extensions = [window.Tiptap.StarterKit];
    if (mediaNode) {
      extensions.push(mediaNode);
    }

    var editor = new window.Tiptap.Editor({
      element: element,
      extensions: extensions,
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

    var mediaUpload = null;
    var mediaTimer = 0;
    var uploadPanel = form.querySelector("[data-media-upload]");
    var uploadName = form.querySelector("[data-media-upload-name]");
    var uploadStatus = form.querySelector("[data-media-upload-status]");
    var uploadBar = form.querySelector("[data-media-upload-bar] span");
    var uploadCancel = form.querySelector("[data-media-cancel]");
    var saveButton = document.querySelector("[data-entry-save]");
    var submitting = false;

    function syncSaveButton() {
      if (!saveButton) {
        return;
      }
      saveButton.disabled = submitting || mediaUpload !== null;
    }

    function setUploadPanel(state, name, status, fraction) {
      if (!uploadPanel) {
        return;
      }
      uploadPanel.hidden = false;
      uploadPanel.dataset.state = state;
      if (uploadName) {
        uploadName.textContent = name;
      }
      if (uploadStatus) {
        uploadStatus.textContent = status;
      }
      if (uploadBar) {
        uploadBar.style.width = Math.max(0, Math.min(100, fraction || 0)) + "%";
      }
      if (uploadCancel) {
        uploadCancel.textContent = state === "error" ? "Dismiss" : "Cancel";
      }
    }

    function hideUploadPanel() {
      window.clearTimeout(mediaTimer);
      if (uploadPanel) {
        uploadPanel.hidden = true;
        uploadPanel.dataset.state = "";
      }
    }

    function syncMediaIds() {
      var input = document.querySelector("#media-ids-input");
      if (!input) {
        return;
      }
      var ids = [];
      (function collect(node) {
        if (!node) {
          return;
        }
        if (node.type === "prefillMedia" && node.attrs && node.attrs.id) {
          ids.push(node.attrs.id);
        }
        (node.content || []).forEach(collect);
      })(editor.getJSON());
      input.value = ids.join(",");
    }

    function insertMedia(meta) {
      editor
        .chain()
        .focus()
        .insertContentAt(editor.state.selection.to, {
          type: "prefillMedia",
          attrs: { id: meta.id, kind: meta.kind },
        })
        .run();
      syncMediaIds();
    }

    editor.on("update", syncMediaIds);

    async function startMediaUpload(file, kind) {
      if (mediaUpload) {
        showError("Finish or cancel the current media upload first.");
        return;
      }
      if (!window.PrefillMedia || !window.PrefillMedia.enabled()) {
        showError("Media uploads are off. This server has no media storage.");
        return;
      }
      clearError();
      hideUploadPanel();
      var controller = new AbortController();
      mediaUpload = { controller: controller, name: file.name };
      setUploadPanel("uploading", file.name, "Encrypting…", 4);
      syncSaveButton();

      try {
        var meta = await window.PrefillMedia.upload(file, kind, {
          signal: controller.signal,
          onProgress: function (progress) {
            if (!mediaUpload) {
              return;
            }
            if (progress.phase === "encrypting") {
              setUploadPanel("uploading", file.name, "Encrypting…", 4);
            } else if (progress.phase === "uploading") {
              setUploadPanel(
                "uploading",
                file.name,
                "Uploading " + Math.round(progress.fraction * 100) + "%",
                progress.fraction * 100,
              );
            }
          },
        });
        mediaUpload = null;
        insertMedia(meta);
        setUploadPanel(
          "done",
          file.name,
          window.PrefillMedia.label(meta.kind) + " added. Encrypted and stored.",
          100,
        );
        if (uploadCancel) {
          uploadCancel.textContent = "Done";
        }
        syncSaveButton();
        mediaTimer = window.setTimeout(hideUploadPanel, 2600);
      } catch (error) {
        mediaUpload = null;
        syncSaveButton();
        if (error && error.name === "AbortError") {
          hideUploadPanel();
          return;
        }
        var message =
          (error && error.message) ||
          "Upload did not finish. Check your connection and try again.";
        setUploadPanel("error", file.name, message, 100);
      }
    }

    form.querySelectorAll("[data-media-input]").forEach(function (input) {
      input.addEventListener("change", function () {
        var file = input.files && input.files[0];
        input.value = "";
        if (file) {
          startMediaUpload(file, input.dataset.mediaInput);
        }
      });
    });

    form.querySelectorAll("[data-media-insert]").forEach(function (button) {
      button.addEventListener("mousedown", function (event) {
        event.preventDefault();
      });
      button.addEventListener("click", function () {
        if (button.disabled) {
          return;
        }
        if (mediaUpload) {
          showError("Finish or cancel the current media upload first.");
          return;
        }
        var input = form.querySelector(
          '[data-media-input="' + button.dataset.mediaInsert + '"]',
        );
        if (input) {
          input.value = "";
          input.click();
        }
      });
    });

    if (uploadCancel) {
      uploadCancel.addEventListener("click", function () {
        if (mediaUpload) {
          mediaUpload.controller.abort();
        } else {
          hideUploadPanel();
        }
      });
    }

    form.addEventListener("submit", async function (event) {
      event.preventDefault();
      if (submitting) {
        return;
      }
      submitting = true;
      clearError();

      if (mediaUpload) {
        submitting = false;
        showError("Waiting for the media upload to finish before saving.");
        syncSaveButton();
        return;
      }

      var saveLabel = saveButton ? saveButton.textContent : "";

      function release() {
        submitting = false;
        form.removeAttribute("aria-busy");
        editor.setEditable(true);
        if (titleInput) {
          titleInput.disabled = false;
        }
        if (saveButton) {
          saveButton.textContent = saveLabel;
        }
        syncSaveButton();
      }

      function abort(message) {
        release();
        showError(message);
      }

      if (decryptionFailed) {
        abort(
          "This entry could not be decrypted. Reload the page and unlock with the right vault passphrase before saving.",
        );
        return;
      }

      if (!(await window.PrefillCrypto.hasKey())) {
        window.PrefillCrypto.requestUnlock();
        abort("Unlock the journal before saving.");
        return;
      }

      var title = titleInput ? titleInput.value.trim() : "";
      if (!title) {
        abort("Give this entry a title before saving.");
        if (titleInput) {
          titleInput.focus();
        }
        return;
      }
      if (title.length > 200) {
        abort("Keep the title under 200 characters.");
        return;
      }

      var html = window.PrefillCrypto.sanitizeHtml(editor.getHTML());
      if (window.PrefillCrypto.plainText(html).length > 100000) {
        abort("This entry is too long. Keep it under 100,000 characters.");
        return;
      }

      var contentInput = document.querySelector("#content-input");
      var encryptedInput = form.querySelector('input[name="encrypted"]');
      if (!contentInput || !encryptedInput) {
        abort("The editor form is incomplete. Reload the page.");
        return;
      }

      syncMediaIds();

      var editorCard = form.querySelector(".editor-card");
      form.setAttribute("aria-busy", "true");
      if (saveButton) {
        saveButton.disabled = true;
        saveButton.textContent = "Encrypting…";
      }
      editor.setEditable(false);
      if (titleInput) {
        titleInput.disabled = true;
      }

      var encryptionFx = null;
      try {
        var encryption = Promise.all([
          window.PrefillCrypto.encryptField("title", title),
          window.PrefillCrypto.encryptField("content", html),
        ]);
        encryptionFx = startEncryptionFx(editorCard, title, html, encryption);
        var ciphers = await encryption;
        if (encryptionFx) {
          await encryptionFx.done;
        }
        if (titleInput) {
          form.querySelectorAll("[data-encrypted-title]").forEach(function (input) {
            input.remove();
          });
          var encryptedTitle = document.createElement("input");
          encryptedTitle.type = "hidden";
          encryptedTitle.name = "title";
          encryptedTitle.value = ciphers[0];
          encryptedTitle.setAttribute("data-encrypted-title", "");
          titleInput.removeAttribute("name");
          form.appendChild(encryptedTitle);
        }
        contentInput.value = ciphers[1];
        encryptedInput.value = "1";
        HTMLFormElement.prototype.submit.call(form);
      } catch (error) {
        if (encryptionFx) {
          encryptionFx.cancel();
        }
        release();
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
