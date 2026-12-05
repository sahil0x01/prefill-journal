(function () {
  "use strict";

  var KIND_LABEL = { image: "Photo", video: "Video", audio: "Audio" };
  var KIND_NOUN = { image: "photo", video: "video", audio: "audio file" };
  var MIME_KINDS = Object.create(null);
  [
    ["image/jpeg", "image"],
    ["image/png", "image"],
    ["image/gif", "image"],
    ["image/webp", "image"],
    ["image/avif", "image"],
    ["video/mp4", "video"],
    ["video/webm", "video"],
    ["video/ogg", "video"],
    ["audio/mpeg", "audio"],
    ["audio/mp4", "audio"],
    ["audio/ogg", "audio"],
    ["audio/wav", "audio"],
    ["audio/x-wav", "audio"],
    ["audio/webm", "audio"],
  ].forEach(function (entry) {
    MIME_KINDS[entry[0]] = entry[1];
  });

  var EXTENSION_MIMES = {
    jpg: "image/jpeg",
    jpeg: "image/jpeg",
    png: "image/png",
    gif: "image/gif",
    webp: "image/webp",
    avif: "image/avif",
    mp4: "video/mp4",
    webm: "video/webm",
    ogv: "video/ogg",
    mp3: "audio/mpeg",
    m4a: "audio/mp4",
    wav: "audio/wav",
    ogg: "audio/ogg",
    oga: "audio/ogg",
  };

  var metadataCache = new Map();
  var objectUrlCache = new Map();
  var loadPromises = new Map();

  function crypto() {
    return window.PrefillCrypto;
  }

  function enabled() {
    return document.body && document.body.dataset.mediaEnabled === "true";
  }

  function maxBytes() {
    var value = document.body ? Number(document.body.dataset.mediaMax) : 0;
    return Number.isFinite(value) && value > 0 ? value : 0;
  }

  function maxMb() {
    return Math.max(1, Math.floor(maxBytes() / (1024 * 1024)));
  }

  function normalizeMime(mime) {
    return String(mime || "")
      .split(";")[0]
      .trim()
      .toLowerCase();
  }

  function kindForMime(mime) {
    return MIME_KINDS[normalizeMime(mime)] || null;
  }

  function mimeForFile(file) {
    var mime = normalizeMime(file && file.type);
    if (mime) {
      return mime;
    }
    var name = String((file && file.name) || "");
    var extension = name.split(".").pop().toLowerCase();
    return EXTENSION_MIMES[extension] || "";
  }

  function label(kind) {
    return KIND_LABEL[kind] || "Media";
  }

  function formatBytes(bytes) {
    var value = Number(bytes) || 0;
    if (value < 1024) {
      return value + " B";
    }
    var units = ["KB", "MB", "GB"];
    var index = -1;
    do {
      value /= 1024;
      index += 1;
    } while (value >= 1024 && index < units.length - 1);
    return (
      (value >= 10 ? Math.round(value) : value.toFixed(1).replace(/\.0$/, "")) +
      " " +
      units[index]
    );
  }

  function formatMime(mime) {
    var normalized = normalizeMime(mime);
    var known = {
      "image/jpeg": "JPEG",
      "image/png": "PNG",
      "image/gif": "GIF",
      "image/webp": "WEBP",
      "image/avif": "AVIF",
      "video/mp4": "MP4",
      "video/webm": "WEBM",
      "video/ogg": "OGG",
      "audio/mpeg": "MP3",
      "audio/mp4": "M4A",
      "audio/ogg": "OGG",
      "audio/wav": "WAV",
      "audio/x-wav": "WAV",
      "audio/webm": "WEBM",
    };
    return (
      known[normalized] ||
      normalized.split("/").pop().replace(/[^a-z0-9]/gi, "").toUpperCase() ||
      "FILE"
    );
  }

  function element(tag, className, text) {
    var node = document.createElement(tag);
    if (className) {
      node.className = className;
    }
    if (text !== undefined) {
      node.textContent = text;
    }
    return node;
  }

  function abortError() {
    if (typeof DOMException === "function") {
      return new DOMException("The upload was canceled.", "AbortError");
    }
    var error = new Error("The upload was canceled.");
    error.name = "AbortError";
    return error;
  }

  function throwIfAborted(signal) {
    if (signal && signal.aborted) {
      throw abortError();
    }
  }

  async function errorMessage(response) {
    try {
      var text = (await response.text()).trim();
      if (text && text.length <= 300 && !/<html/i.test(text)) {
        return text;
      }
    } catch (error) {
      /* use the generic message */
    }
    return "The request failed. Try again.";
  }

  async function api(path, options) {
    options = options || {};
    var headers = Object.assign({ Accept: "application/json" }, options.headers || {});
    var init = {
      method: options.method || "GET",
      credentials: "same-origin",
      cache: "no-store",
      headers: headers,
    };
    if (options.body !== undefined) {
      init.body = options.body;
      if (!headers["Content-Type"]) {
        headers["Content-Type"] = "application/json";
      }
    }
    if (options.signal) {
      init.signal = options.signal;
    }
    var response = await fetch(path, init);
    if (!response.ok) {
      throw new Error(await errorMessage(response));
    }
    if (response.status === 204) {
      return null;
    }
    return response.json();
  }

  async function ensureUnlocked() {
    if (await crypto().hasKey()) {
      return;
    }
    var unlocked = await crypto().requestUnlock();
    if (!unlocked || !(await crypto().hasKey())) {
      throw new Error("Unlock your journal to add media.");
    }
  }

  function putObject(target, bytes, options) {
    options = options || {};
    return new Promise(function (resolve, reject) {
      var xhr = new XMLHttpRequest();
      var signal = options.signal;
      var settled = false;

      function finish(callback, value) {
        if (settled) {
          return;
        }
        settled = true;
        if (signal) {
          signal.removeEventListener("abort", onAbort);
        }
        callback(value);
      }

      function onAbort() {
        xhr.abort();
      }

      xhr.open(target.method || "PUT", target.url, true);
      xhr.setRequestHeader("Content-Type", "application/octet-stream");
      (target.headers || []).forEach(function (header) {
        xhr.setRequestHeader(header[0], header[1]);
      });
      xhr.upload.onprogress = function (event) {
        if (event.lengthComputable && options.onProgress) {
          options.onProgress(event.loaded / event.total);
        }
      };
      xhr.onload = function () {
        if (xhr.status >= 200 && xhr.status < 300) {
          finish(resolve);
        } else {
          finish(
            reject,
            new Error(
              "Upload did not finish. Check your connection and try again.",
            ),
          );
        }
      };
      xhr.onerror = function () {
        finish(
          reject,
          new Error(
            "Upload did not finish. Check your connection and try again.",
          ),
        );
      };
      xhr.onabort = function () {
        finish(reject, abortError());
      };
      if (signal) {
        if (signal.aborted) {
          finish(reject, abortError());
          return;
        }
        signal.addEventListener("abort", onAbort);
      }
      xhr.send(bytes);
    });
  }

  async function removeRemote(id) {
    try {
      await api("/api/media/" + encodeURIComponent(id), { method: "DELETE" });
    } catch (error) {
      /* best-effort cleanup for an upload that never completed */
    }
  }

  async function upload(file, kind, options) {
    options = options || {};
    if (!enabled()) {
      throw new Error("Media uploads are off. This server has no media storage.");
    }
    if (!file || !file.size) {
      throw new Error("That file is empty.");
    }
    var mime = mimeForFile(file);
    var actualKind = kindForMime(mime);
    if (!actualKind || actualKind !== kind) {
      throw new Error("That file is not a " + (KIND_NOUN[kind] || "supported file") + " this browser can show.");
    }
    if (file.size > maxBytes()) {
      throw new Error(
        "That file is too large. Files can be up to " + maxMb() + " MB.",
      );
    }

    throwIfAborted(options.signal);
    await ensureUnlocked();
    throwIfAborted(options.signal);

    if (options.onProgress) {
      options.onProgress({ phase: "encrypting", fraction: 0 });
    }
    var name = await crypto().encryptField(
      "media-name",
      file.name || "encrypted media",
    );
    throwIfAborted(options.signal);

    var presign = await api("/api/media/presign", {
      method: "POST",
      body: JSON.stringify({
        kind: kind,
        mime: mime,
        size: file.size,
        name: name,
      }),
      signal: options.signal,
    });
    var id = presign.id;
    try {
      var plain = new Uint8Array(await file.arrayBuffer());
      throwIfAborted(options.signal);
      var encrypted = await crypto().encryptBytes("media", plain);
      plain = null;
      throwIfAborted(options.signal);
      await putObject(presign.upload, encrypted, {
        signal: options.signal,
        onProgress: function (fraction) {
          if (options.onProgress) {
            options.onProgress({
              phase: "uploading",
              fraction: 0.1 + fraction * 0.85,
            });
          }
        },
      });
      throwIfAborted(options.signal);
      var meta = await api(
        "/api/media/" + encodeURIComponent(id) + "/complete",
        {
          method: "POST",
          body: JSON.stringify({ bytes: encrypted.byteLength }),
          signal: options.signal,
        },
      );
      metadataCache.set(String(meta.id), meta);
      if (options.onProgress) {
        options.onProgress({ phase: "done", fraction: 1 });
      }
      return meta;
    } catch (error) {
      await removeRemote(id);
      throw error;
    }
  }

  async function metadata(id) {
    var key = String(id);
    if (metadataCache.has(key)) {
      return metadataCache.get(key);
    }
    var meta = await api("/api/media/" + encodeURIComponent(key));
    metadataCache.set(key, meta);
    return meta;
  }

  function objectUrl(id) {
    var key = String(id);
    if (objectUrlCache.has(key)) {
      return Promise.resolve(objectUrlCache.get(key));
    }
    if (loadPromises.has(key)) {
      return loadPromises.get(key);
    }
    var promise = (async function () {
      if (!(await crypto().hasKey())) {
        throw new Error("This file is locked. Unlock your journal to open it.");
      }
      var meta = await metadata(key);
      var download = await api(
        "/api/media/" + encodeURIComponent(key) + "/url",
      );
      var sameOrigin =
        download.url.charAt(0) === "/" ||
        download.url.indexOf(window.location.origin + "/") === 0;
      var response = await fetch(download.url, {
        credentials: sameOrigin ? "same-origin" : "omit",
        cache: "no-store",
      });
      if (!response.ok) {
        throw new Error(
          "This file did not download. Check your connection and try again.",
        );
      }
      var encrypted = new Uint8Array(await response.arrayBuffer());
      var plain = await crypto().decryptBytes("media", encrypted);
      var name = "Encrypted media";
      try {
        name = await crypto().decryptField("media-name", meta.name);
      } catch (error) {
        /* keep a safe fallback */
      }
      var url = URL.createObjectURL(
        new Blob([plain], { type: normalizeMime(meta.mime) }),
      );
      var result = { url: url, meta: meta, name: name };
      objectUrlCache.set(key, result);
      return result;
    })();
    loadPromises.set(key, promise);
    promise.catch(function () {
      loadPromises.delete(key);
    });
    return promise;
  }

  function forget(id) {
    var key = String(id);
    metadataCache.delete(key);
    loadPromises.delete(key);
    var result = objectUrlCache.get(key);
    if (result) {
      URL.revokeObjectURL(result.url);
      objectUrlCache.delete(key);
    }
  }

  function loadingBlock() {
    var block = element("div", "media-block media-block--loading");
    var shutter = element("span", "media-shutter");
    shutter.setAttribute("aria-hidden", "true");
    var copy = element("div", "media-block__state");
    var title = element("p", "media-block__title", "Decrypting in this browser…");
    var note = element(
      "p",
      "media-block__note mono",
      "The file opens only in this tab.",
    );
    copy.appendChild(title);
    copy.appendChild(note);
    block.appendChild(shutter);
    block.appendChild(copy);
    return block;
  }

  function errorBlock(kind, message, options, retry) {
    options = options || {};
    var block = element("div", "media-block media-block--error");
    block.setAttribute("role", "alert");
    var mark = element("span", "media-block__mark");
    mark.setAttribute("aria-hidden", "true");
    var copy = element("div", "media-block__state");
    copy.appendChild(element("p", "media-block__title", "This file did not open."));
    copy.appendChild(
      element(
        "p",
        "media-block__note",
        message || "It could not be decrypted in this browser.",
      ),
    );
    var actions = element("div", "media-block__actions");
    var again = element("button", "btn btn--small", "Try again");
    again.type = "button";
    again.addEventListener("click", retry);
    actions.appendChild(again);
    if (options.onRemove) {
      var remove = element("button", "btn btn--small", "Remove");
      remove.type = "button";
      remove.addEventListener("click", options.onRemove);
      actions.appendChild(remove);
    }
    copy.appendChild(actions);
    block.appendChild(mark);
    block.appendChild(copy);
    return block;
  }

  function buildBlock(result, options) {
    options = options || {};
    var meta = result.meta || {};
    var kind = meta.kind === "video" || meta.kind === "audio" ? meta.kind : "image";
    var name = result.name || "Encrypted media";
    var figure = element("figure", "media-block media-block--" + kind);
    figure.setAttribute("data-media-block", String(meta.id));
    var frame = element("div", "media-block__frame");

    if (kind === "image") {
      var image = document.createElement("img");
      image.src = result.url;
      image.alt = (meta.kind === "image" ? "Photo: " : "File: ") + name;
      image.loading = "lazy";
      image.decoding = "async";
      frame.appendChild(image);
    } else if (kind === "video") {
      var video = document.createElement("video");
      video.className = "media-block__video";
      video.src = result.url;
      video.controls = true;
      video.playsInline = true;
      video.preload = "metadata";
      video.setAttribute("aria-label", "Video: " + name);
      frame.appendChild(video);
    } else {
      frame.classList.add("media-block__frame--audio");
      var audio = document.createElement("audio");
      audio.className = "media-block__audio";
      audio.src = result.url;
      audio.controls = true;
      audio.preload = "metadata";
      audio.setAttribute("aria-label", "Audio: " + name);
      frame.appendChild(audio);
    }

    var caption = element("figcaption", "media-block__meta");
    var labelWrap = element("span", "media-block__caption");
    labelWrap.appendChild(element("span", "media-block__name", name));
    labelWrap.appendChild(
      element(
        "span",
        "media-block__format mono",
        formatMime(meta.mime) + "  " + formatBytes(meta.size_bytes),
      ),
    );
    caption.appendChild(labelWrap);

    if (options.onRemove) {
      var remove = element(
        "button",
        "media-block__remove",
        "Remove",
      );
      remove.type = "button";
      remove.setAttribute("aria-label", "Remove " + name);
      remove.addEventListener("click", options.onRemove);
      caption.appendChild(remove);
    }

    figure.appendChild(frame);
    figure.appendChild(caption);
    return figure;
  }

  function attach(host, id, kind, options) {
    if (!host) {
      return { destroy: function () {} };
    }
    options = options || {};
    var key = String(id);
    var normalKind = kind === "video" || kind === "audio" ? kind : "image";
    var token = String((Number(host.dataset.mediaToken) || 0) + 1);
    host.dataset.mediaToken = token;
    host.dataset.mediaId = key;
    host.dataset.mediaKind = normalKind;
    host.removeAttribute("data-media-ready");
    host.classList.add("media-slot");
    host.replaceChildren(loadingBlock());

    function current() {
      return host.dataset.mediaToken === token;
    }

    function retry() {
      attach(host, key, normalKind, options);
    }

    objectUrl(key)
      .then(function (result) {
        if (!current()) {
          return;
        }
        host.replaceChildren(buildBlock(result, options));
        host.dataset.mediaReady = "1";
      })
      .catch(function (error) {
        if (!current()) {
          return;
        }
        host.replaceChildren(
          errorBlock(normalKind, error.message, options, retry),
        );
      });

    return {
      destroy: function () {
        host.dataset.mediaToken = String(Number(token) + 1);
      },
    };
  }

  function enhance(root) {
    if (!root) {
      return;
    }
    root
      .querySelectorAll("div[data-media-id]:not([data-media-ready])")
      .forEach(function (host) {
        if (host.dataset.mediaToken) {
          return;
        }
        attach(
          host,
          host.dataset.mediaId,
          host.dataset.mediaKind,
          { editable: false },
        );
      });
  }

  function list(input) {
    var container = document.createElement("div");
    container.innerHTML = crypto().sanitizeHtml(input);
    var media = [];
    container.querySelectorAll("[data-media-id]").forEach(function (node) {
      media.push({
        id: Number(node.getAttribute("data-media-id")),
        kind: node.getAttribute("data-media-kind"),
      });
    });
    return media;
  }

  function exportHtml(input) {
    var container = document.createElement("div");
    container.innerHTML = crypto().sanitizeHtml(input);
    container.querySelectorAll("[data-media-id]").forEach(function (node) {
      var kind = node.getAttribute("data-media-kind");
      node.replaceWith(
        element("p", "", "[" + label(kind) + " attached to this entry]"),
      );
    });
    return container.innerHTML;
  }

  window.addEventListener("pagehide", function () {
    objectUrlCache.forEach(function (result) {
      URL.revokeObjectURL(result.url);
    });
    objectUrlCache.clear();
    loadPromises.clear();
  });

  window.PrefillMedia = {
    enabled: enabled,
    maxBytes: maxBytes,
    maxMb: maxMb,
    kindForMime: kindForMime,
    mimeForFile: mimeForFile,
    label: label,
    formatBytes: formatBytes,
    upload: upload,
    attach: attach,
    enhance: enhance,
    forget: forget,
    list: list,
    exportHtml: exportHtml,
  };
})();
