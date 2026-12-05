(function () {
  "use strict";

  var pendingSearch = null;
  var entriesCache = null;

  function crypto() {
    return window.PrefillCrypto;
  }

  function nextFrame() {
    return new Promise(function (resolve) {
      window.requestAnimationFrame(function () {
        window.requestAnimationFrame(resolve);
      });
    });
  }

  function skeletonStack(count) {
    var stack = document.createElement("div");
    stack.className = "skeleton-stack";
    stack.setAttribute("aria-hidden", "true");
    stack.setAttribute("data-skeleton-stack", "");
    var widths = ["", "skeleton-line--medium", "skeleton-line--short"];
    for (var i = 0; i < count; i += 1) {
      var line = document.createElement("span");
      line.className = "skeleton-line " + widths[i % widths.length];
      stack.appendChild(line);
    }
    return stack;
  }

  function markTitleLoading(element) {
    if (!element || element.dataset.decrypted === "1") {
      return;
    }
    element.classList.add("skeleton-text");
    element.textContent = "";
  }

  function markContentLoading(element) {
    if (!element || element.dataset.decrypted === "1") {
      return;
    }
    element.textContent = "";
    element.appendChild(skeletonStack(3));
    element.dataset.skeleton = "1";
    element.setAttribute("aria-busy", "true");
  }

  function clearContentLoading(element) {
    delete element.dataset.skeleton;
    element.removeAttribute("aria-busy");
    element
      .querySelectorAll("[data-skeleton-stack]")
      .forEach(function (node) {
        node.remove();
      });
  }

  function wordCountElement(contentElement) {
    var article = contentElement.closest("article");
    return article
      ? article.querySelector("[data-word-count]")
      : document.querySelector('[data-word-count="full"]');
  }

  function markWordLoading(element) {
    if (!element) {
      return;
    }
    element.classList.add("skeleton-text", "skeleton-text--inline");
    element.textContent = "";
  }

  function clearWordLoading(element) {
    if (element) {
      element.classList.remove("skeleton-text", "skeleton-text--inline");
    }
  }

  function mediaIndex(summary, compact) {
    var wrap = document.createElement("div");
    wrap.className = "media-index" + (compact ? " media-index--inline" : "");
    var mark = document.createElement("span");
    mark.className = "media-index__mark";
    mark.setAttribute("aria-hidden", "true");
    var count = document.createElement("p");
    count.className = "media-index__count";
    count.textContent = summary;
    wrap.appendChild(mark);
    wrap.appendChild(count);
    if (!compact) {
      var note = document.createElement("span");
      note.className = "media-index__note";
      note.textContent = "Stored encrypted";
      wrap.appendChild(note);
    }
    return wrap;
  }

  async function fetchEntries() {
    if (entriesCache) {
      return entriesCache;
    }
    var response = await fetch("/api/journal/entries?all=1", {
      credentials: "same-origin",
      headers: { Accept: "application/json" },
    });
    if (response.status === 401) {
      throw new Error("Your session expired.");
    }
    if (!response.ok) {
      throw new Error("The journal could not be loaded.");
    }
    var payload = await response.json();
    entriesCache = payload.entries || [];
    return entriesCache;
  }

  async function decryptEntry(entry) {
    var api = crypto();
    if (!entry.encrypted) {
      return {
        id: entry.id,
        title: entry.title,
        content: api.sanitizeHtml(entry.content),
        created_at: entry.created_at,
        encrypted: false,
      };
    }
    return {
      id: entry.id,
      title: await api.decryptField("title", entry.title),
      content: api.sanitizeHtml(
        await api.decryptField("content", entry.content),
      ),
      created_at: entry.created_at,
      encrypted: true,
    };
  }

  async function decryptAll() {
    if (!(await crypto().hasKey())) {
      return null;
    }
    var entries = await fetchEntries();
    var decrypted = [];
    for (var i = 0; i < entries.length; i += 1) {
      try {
        decrypted.push(await decryptEntry(entries[i]));
      } catch (error) {
        decrypted.push({
          id: entries[i].id,
          title: "Could not decrypt this entry",
          content: "",
          created_at: entries[i].created_at,
          encrypted: true,
        });
      }
    }
    return decrypted;
  }

  async function decorate(root) {
    if (!(await crypto().hasKey())) {
      return;
    }
    var scope = root || document;

    // The entry editor owns its own decryption and loading state.
    function outsideEditor(elements) {
      return Array.prototype.filter.call(elements, function (element) {
        return !element.closest("[data-entry-editor]");
      });
    }

    var titles = outsideEditor(scope.querySelectorAll("[data-cipher-title]"));
    var contents = outsideEditor(
      scope.querySelectorAll("[data-cipher-content]"),
    );
    for (var t = 0; t < titles.length; t += 1) {
      markTitleLoading(titles[t]);
    }
    for (var c = 0; c < contents.length; c += 1) {
      if (contents[c].dataset.decrypted === "1") {
        continue;
      }
      markContentLoading(contents[c]);
      markWordLoading(wordCountElement(contents[c]));
    }
    await nextFrame();

    for (var i = 0; i < titles.length; i += 1) {
      var titleElement = titles[i];
      if (titleElement.dataset.decrypted === "1") {
        continue;
      }
      try {
        titleElement.textContent = await crypto().decryptField(
          "title",
          titleElement.dataset.cipherTitle,
        );
        titleElement.classList.remove("skeleton-text");
        titleElement.dataset.decrypted = "1";
      } catch (error) {
        titleElement.classList.remove("skeleton-text");
        titleElement.textContent = "Encrypted entry";
      }
    }

    for (var j = 0; j < contents.length; j += 1) {
      var contentElement = contents[j];
      if (contentElement.dataset.decrypted === "1") {
        continue;
      }
      try {
        var html = crypto().sanitizeHtml(
          await crypto().decryptField(
            "content",
            contentElement.dataset.cipherContent,
          ),
        );
        clearContentLoading(contentElement);
        var summary = crypto().mediaSummary(html);
        var isView = Boolean(contentElement.closest(".entry-full"));
        if (isView) {
          contentElement.innerHTML = html;
          if (window.PrefillMedia) {
            window.PrefillMedia.enhance(contentElement);
          }
        } else if (summary && !crypto().plainText(html).trim()) {
          contentElement.replaceChildren(mediaIndex(summary, false));
        } else {
          contentElement.innerHTML = html;
          if (summary) {
            contentElement.appendChild(mediaIndex(summary, true));
          }
        }
        contentElement.dataset.decrypted = "1";
        var words = wordCountElement(contentElement);
        clearWordLoading(words);
        if (words) {
          var count = crypto().wordCount(html);
          words.textContent = count + (count === 1 ? " word" : " words");
        }
      } catch (error) {
        clearContentLoading(contentElement);
        var failedWords = wordCountElement(contentElement);
        clearWordLoading(failedWords);
        if (failedWords) {
          failedWords.textContent = "—";
        }
        contentElement.innerHTML =
          '<p class="muted">This entry could not be decrypted in this browser.</p>';
      }
    }
  }

  async function updateDashboardWords() {
    var targets = document.querySelectorAll("[data-stat-words]");
    if (!targets.length) {
      return;
    }
    if (!(await crypto().hasKey())) {
      return;
    }
    targets.forEach(function (element) {
      element.classList.add("skeleton-text", "skeleton-text--stat");
      element.textContent = "";
    });
    var entries = null;
    try {
      entries = await decryptAll();
    } catch (error) {
      entries = null;
    }
    targets.forEach(function (element) {
      element.classList.remove("skeleton-text", "skeleton-text--stat");
    });
    if (!entries) {
      targets.forEach(function (element) {
        element.textContent = "—";
      });
      return;
    }
    var total = entries.reduce(function (sum, entry) {
      return sum + crypto().wordCount(entry.content);
    }, 0);
    targets.forEach(function (element) {
      element.textContent = String(total);
    });
  }

  function escapeHtml(value) {
    return crypto().escapeHtml(value);
  }

  function formatDate(timestamp) {
    var date = new Date(timestamp * 1000);
    var now = new Date();
    var today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
    var that = new Date(date.getFullYear(), date.getMonth(), date.getDate());
    var diff = Math.round((today - that) / 86400000);
    if (diff === 0) {
      return "Today";
    }
    if (diff === 1) {
      return "Yesterday";
    }
    return date.toLocaleDateString(undefined, {
      month: "long",
      day: "numeric",
      year: "numeric",
    });
  }

  function buildResult(entry) {
    var article = document.createElement("article");
    article.className = "entry-card entry-card--search";
    var snippet = crypto().plainText(entry.content).replace(/\s+/g, " ").trim();
    if (snippet.length > 240) {
      snippet = snippet.slice(0, 240).replace(/\s+\S*$/, "") + "…";
    }
    var words = crypto().wordCount(entry.content);

    var head = document.createElement("header");
    head.className = "entry-card__head";
    var meta = document.createElement("div");
    meta.className = "entry-card__meta";
    var timeElement = document.createElement("time");
    timeElement.className = "entry-card__date";
    timeElement.datetime = new Date(entry.created_at * 1000).toISOString();
    timeElement.textContent = formatDate(entry.created_at);
    meta.appendChild(timeElement);
    var stats = document.createElement("span");
    stats.className = "entry-card__stats";
    stats.textContent = words + (words === 1 ? " word" : " words");
    head.appendChild(meta);
    head.appendChild(stats);

    var title = document.createElement("h2");
    title.className = "entry-card__title";
    var link = document.createElement("a");
    link.href = "/journal/view?id=" + encodeURIComponent(entry.id);
    link.textContent = entry.title;
    title.appendChild(link);

    var body = document.createElement("div");
    body.className = "entry-card__body";
    var prose = document.createElement("p");
    prose.className = "muted";
    prose.textContent = snippet || "No text in this entry yet.";
    body.appendChild(prose);

    var footer = document.createElement("footer");
    footer.className = "entry-card__foot";
    var number = document.createElement("span");
    number.className = "mono muted";
    number.textContent = "Entry #" + entry.id;
    var actions = document.createElement("div");
    actions.className = "entry-card__actions";
    actions.innerHTML =
      '<a class="btn btn--small" href="/journal/view?id=' +
      encodeURIComponent(entry.id) +
      '">Read</a>' +
      '<a class="btn btn--small" href="/journal/edit?id=' +
      encodeURIComponent(entry.id) +
      '">Edit</a>' +
      '<a class="btn btn--small btn--danger" href="/journal/delete?id=' +
      encodeURIComponent(entry.id) +
      '">Delete</a>';
    footer.appendChild(number);
    footer.appendChild(actions);

    article.appendChild(head);
    article.appendChild(title);
    article.appendChild(body);
    article.appendChild(footer);
    return article;
  }

  function resultsElements() {
    return {
      form: document.querySelector("[data-journal-search]"),
      input: document.querySelector("#journal-search"),
      results: document.querySelector("[data-search-results]"),
      feed: document.querySelector("[data-search-feed]"),
      count: document.querySelector("[data-search-count]"),
      heading: document.querySelector("[data-search-heading]"),
      clear: document.querySelector("[data-search-clear]"),
      regular: document.querySelector("[data-feed-region]"),
    };
  }

  function buildSkeletonCard() {
    var article = document.createElement("article");
    article.className = "entry-card entry-card--skeleton";
    article.setAttribute("aria-hidden", "true");

    var head = document.createElement("header");
    head.className = "entry-card__head";
    var date = document.createElement("span");
    date.className = "skeleton-line skeleton-line--date";
    var meta = document.createElement("span");
    meta.className = "skeleton-line skeleton-line--meta";
    head.appendChild(date);
    head.appendChild(meta);

    var title = document.createElement("h2");
    title.className = "entry-card__title";
    var titleLine = document.createElement("span");
    titleLine.className = "skeleton-line skeleton-line--title";
    title.appendChild(titleLine);

    article.appendChild(head);
    article.appendChild(title);
    article.appendChild(skeletonStack(3));
    return article;
  }

  function showSearchLoading(query) {
    var ui = resultsElements();
    if (ui.heading) {
      ui.heading.textContent = 'Search results for "' + query + '"';
    }
    if (ui.count) {
      ui.count.textContent = "Decrypting in this browser…";
    }
    if (ui.feed) {
      ui.feed.textContent = "";
      for (var i = 0; i < 3; i += 1) {
        ui.feed.appendChild(buildSkeletonCard());
      }
    }
    if (ui.results) {
      ui.results.hidden = false;
      ui.results.setAttribute("aria-busy", "true");
    }
    if (ui.regular) {
      ui.regular.hidden = true;
    }
  }

  async function runSearch(rawQuery) {
    var ui = resultsElements();
    var query = String(rawQuery || "").trim();
    if (!query) {
      clearSearch();
      return;
    }
    if (!(await crypto().hasKey())) {
      pendingSearch = query;
      crypto().requestUnlock();
      return;
    }

    var entries;
    try {
      showSearchLoading(query);
      entries = await decryptAll();
    } catch (error) {
      if (ui.results) {
        ui.results.removeAttribute("aria-busy");
      }
      if (ui.feed) {
        ui.feed.textContent = "";
      }
      if (ui.count) {
        ui.count.textContent =
          "Search could not run. Reload the page and try again.";
      }
      return;
    }
    if (!entries) {
      if (ui.results) {
        ui.results.removeAttribute("aria-busy");
        ui.results.hidden = true;
      }
      if (ui.regular) {
        ui.regular.hidden = false;
      }
      pendingSearch = query;
      crypto().requestUnlock();
      return;
    }

    pendingSearch = null;
    if (ui.results) {
      ui.results.removeAttribute("aria-busy");
    }
    if (ui.heading) {
      ui.heading.textContent = 'Search results for "' + query + '"';
    }
    var needle = query.toLowerCase();
    var matches = entries.filter(function (entry) {
      return (
        entry.title.toLowerCase().indexOf(needle) !== -1 ||
        crypto().plainText(entry.content).toLowerCase().indexOf(needle) !== -1
      );
    });

    if (ui.count) {
      ui.count.textContent =
        matches.length +
        (matches.length === 1 ? " matching entry" : " matching entries");
    }
    if (ui.feed) {
      ui.feed.textContent = "";
      matches.forEach(function (entry) {
        ui.feed.appendChild(buildResult(entry));
      });
    }
    if (ui.results) {
      ui.results.hidden = false;
    }
    if (ui.regular) {
      ui.regular.hidden = true;
    }

    var params = new URLSearchParams(window.location.search);
    params.set("q", query);
    window.history.replaceState(null, "", "/journal?" + params.toString());
  }

  function clearSearch() {
    var ui = resultsElements();
    pendingSearch = null;
    if (ui.input) {
      ui.input.value = "";
    }
    if (ui.results) {
      ui.results.hidden = true;
      ui.results.removeAttribute("aria-busy");
    }
    if (ui.regular) {
      ui.regular.hidden = false;
    }
    var params = new URLSearchParams(window.location.search);
    params.delete("q");
    var query = params.toString();
    window.history.replaceState(
      null,
      "",
      "/journal" + (query ? "?" + query : ""),
    );
  }

  function bind() {
    var ui = resultsElements();
    if (ui.form) {
      ui.form.addEventListener("submit", function (event) {
        event.preventDefault();
        runSearch(ui.input ? ui.input.value : "");
      });
    }
    if (ui.clear) {
      ui.clear.addEventListener("click", clearSearch);
    }
    if (ui.input && ui.input.value.trim()) {
      runSearch(ui.input.value);
    }
  }

  async function init() {
    bind();
    if (await crypto().hasKey()) {
      await decorate();
      await updateDashboardWords();
    }
    window.addEventListener("prefill:vault-unlocked", function () {
      decorate();
      updateDashboardWords();
      if (pendingSearch) {
        runSearch(pendingSearch);
      }
    });
    window.addEventListener("prefill:vault-locked", function () {
      window.location.reload();
    });
  }

  window.PrefillJournal = {
    fetchEntries: fetchEntries,
    decryptAll: decryptAll,
    decorate: decorate,
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init, { once: true });
  } else {
    init();
  }
})();
