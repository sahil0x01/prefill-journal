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

    await waitForVault();

    var decryptionFailed = false;
    var titleInput = document.querySelector("#entry-title");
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
        var words = window.PrefillCrypto.wordCount(editor.getHTML());
        var label = document.querySelector("#editor-words");
        if (label) {
          label.textContent = words + (words === 1 ? " word" : " words");
        }
      },
    });

    element.dataset.ready = "1";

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
      if (submitting) {
        return;
      }
      event.preventDefault();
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

      try {
        var titleCipher = await window.PrefillCrypto.encryptField("title", title);
        var contentCipher = await window.PrefillCrypto.encryptField(
          "content",
          html,
        );
        if (titleInput) {
          titleInput.value = titleCipher;
        }
        contentInput.value = contentCipher;
        encryptedInput.value = "1";
        submitting = true;
        HTMLFormElement.prototype.submit.call(form);
      } catch (error) {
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
