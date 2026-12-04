(function () {
  "use strict";

  function init() {
    var editorElement = document.querySelector("#editor");
    if (!editorElement) {
      return;
    }

    var tiptap = window.Tiptap;
    if (!tiptap || !tiptap.Editor || !tiptap.StarterKit) {
      // The hidden input still carries the server-rendered content, so the
      // entry can be saved even if the editor bundle fails to load.
      return;
    }

    var form = document.querySelector("#entry-form");
    var contentInput = document.querySelector("#content-input");
    var wordsElement = document.querySelector("#editor-words");
    var toolbar = document.querySelector(".editor-toolbar");

    var editor = new tiptap.Editor({
      element: editorElement,
      extensions: [tiptap.StarterKit],
      content: editorElement.dataset.content || "",
      editorProps: {
        attributes: {
          class: "ProseMirror",
          "aria-label": "Journal entry",
        },
      },
    });

    function wordCount() {
      var text = editor.getText().trim();
      if (!text) {
        return 0;
      }
      return text.split(/\s+/).length;
    }

    function updateWords() {
      if (!wordsElement) {
        return;
      }
      var count = wordCount();
      wordsElement.textContent = count + (count === 1 ? " word" : " words");
    }

    function updateEmptyState() {
      editorElement.classList.toggle(
        "is-empty",
        editor.getText().trim().length === 0,
      );
    }

    function commandIsActive(command, level) {
      switch (command) {
        case "toggleBold":
          return editor.isActive("bold");
        case "toggleItalic":
          return editor.isActive("italic");
        case "toggleStrike":
          return editor.isActive("strike");
        case "toggleCode":
          return editor.isActive("code");
        case "toggleHeading":
          return editor.isActive("heading", { level: level });
        case "toggleBulletList":
          return editor.isActive("bulletList");
        case "toggleOrderedList":
          return editor.isActive("orderedList");
        case "toggleBlockquote":
          return editor.isActive("blockquote");
        default:
          return null;
      }
    }

    function updateToolbar() {
      if (!toolbar) {
        return;
      }
      toolbar.querySelectorAll("[data-editor-command]").forEach(function (button) {
        var active = commandIsActive(
          button.dataset.editorCommand,
          Number(button.dataset.level || 0),
        );
        if (active !== null) {
          button.setAttribute("aria-pressed", active ? "true" : "false");
        }
      });
    }

    function syncContent() {
      if (contentInput) {
        contentInput.value = editor.getHTML();
      }
      updateWords();
      updateEmptyState();
      updateToolbar();
    }

    function runCommand(button) {
      var command = button.dataset.editorCommand;
      var chain = editor.chain().focus();

      switch (command) {
        case "toggleBold":
          chain.toggleBold().run();
          break;
        case "toggleItalic":
          chain.toggleItalic().run();
          break;
        case "toggleStrike":
          chain.toggleStrike().run();
          break;
        case "toggleCode":
          chain.toggleCode().run();
          break;
        case "toggleHeading":
          chain.toggleHeading({ level: Number(button.dataset.level || 2) }).run();
          break;
        case "toggleBulletList":
          chain.toggleBulletList().run();
          break;
        case "toggleOrderedList":
          chain.toggleOrderedList().run();
          break;
        case "toggleBlockquote":
          chain.toggleBlockquote().run();
          break;
        case "setParagraph":
          chain.setParagraph().run();
          break;
        case "setHorizontalRule":
          chain.setHorizontalRule().run();
          break;
        case "undo":
          editor.chain().focus().undo().run();
          break;
        case "redo":
          editor.chain().focus().redo().run();
          break;
        default:
          break;
      }

      syncContent();
    }

    if (toolbar) {
      // Keep focus in the editor when a toolbar button is pressed so typing
      // continues immediately after applying a format.
      toolbar.addEventListener("mousedown", function (event) {
        if (event.target.closest("[data-editor-command]")) {
          event.preventDefault();
        }
      });

      toolbar.addEventListener("click", function (event) {
        var button = event.target.closest("[data-editor-command]");
        if (!button) {
          return;
        }
        event.preventDefault();
        runCommand(button);
      });
    }

    editor.on("update", syncContent);
    editor.on("selectionUpdate", updateToolbar);
    editor.on("focus", updateToolbar);

    if (form) {
      form.addEventListener("submit", function () {
        if (contentInput) {
          contentInput.value = editor.getHTML();
        }
      });
    }

    syncContent();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init, { once: true });
  } else {
    init();
  }
})();
