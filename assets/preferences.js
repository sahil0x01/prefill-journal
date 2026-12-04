(function () {
  "use strict";

  var root = document.documentElement;
  var theme = "midnight";
  var font = "instrument";
  var size = "regular";
  var timezone = "auto";

  try {
    var storedTheme = window.localStorage.getItem("prefill.theme");
    if (storedTheme === "midnight" || storedTheme === "paper" || storedTheme === "contrast") {
      theme = storedTheme;
    }
    var storedFont = window.localStorage.getItem("prefill.font");
    if (storedFont === "instrument" || storedFont === "mono" || storedFont === "system") {
      font = storedFont;
    }
    var storedSize = window.localStorage.getItem("prefill.size");
    if (storedSize === "compact" || storedSize === "regular" || storedSize === "large") {
      size = storedSize;
    }
    var storedTimezone = window.localStorage.getItem("prefill.timezone");
    if (storedTimezone === "auto" || storedTimezone === "utc") {
      timezone = storedTimezone;
    }
  } catch (error) {
    /* Storage can be disabled; defaults still work. */
  }

  root.dataset.theme = theme;
  root.dataset.font = font;
  root.dataset.size = size;

  var offset = 0;
  if (timezone === "auto") {
    offset = -new Date().getTimezoneOffset();
  }

  var cookieName = "tz_offset=";
  var hasCookie = document.cookie.split("; ").some(function (part) {
    return part.indexOf(cookieName) === 0;
  });
  var nextCookie =
    cookieName +
    String(offset) +
    "; path=/; SameSite=Lax; max-age=31536000";

  if (!hasCookie || document.cookie.indexOf(cookieName + String(offset) + ";") === -1) {
    document.cookie = nextCookie;
  }

  // The first response may have rendered UTC dates before the browser could
  // send its offset. Reload once so the server can render local days.
  if (!hasCookie && timezone === "auto") {
    try {
      if (!window.sessionStorage.getItem("prefill.tz.reloaded")) {
        window.sessionStorage.setItem("prefill.tz.reloaded", "1");
        window.location.reload();
      }
    } catch (error) {
      /* no-op */
    }
  }
})();
