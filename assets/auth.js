(function () {
  "use strict";

  var form = document.querySelector("#register-form");
  if (!form) {
    return;
  }

  var errorBox = form.querySelector("[data-encryption-error]");
  var submitting = false;

  function showError(message) {
    if (!errorBox) {
      return;
    }
    errorBox.textContent = message;
    errorBox.hidden = false;
  }

  function clearError() {
    if (errorBox) {
      errorBox.textContent = "";
      errorBox.hidden = true;
    }
  }

  form.addEventListener("submit", async function (event) {
    if (submitting) {
      return;
    }
    event.preventDefault();
    clearError();

    var password = form.querySelector("#register-password");
    var passphrase = form.querySelector("#vault-passphrase");
    var confirmation = form.querySelector("#vault-confirm");
    if (!password || !passphrase || !confirmation) {
      return;
    }

    var accountPassword = password.value;
    var vaultPassphrase = passphrase.value;
    if (vaultPassphrase.length < 8) {
      showError("Use at least 8 characters for the vault passphrase.");
      passphrase.focus();
      return;
    }
    if (vaultPassphrase !== confirmation.value) {
      showError("The two vault passphrases do not match.");
      confirmation.focus();
      return;
    }
    if (vaultPassphrase === accountPassword) {
      showError(
        "Choose a vault passphrase different from your login password.",
      );
      passphrase.focus();
      return;
    }
    if (!window.PrefillCrypto) {
      showError("Encryption could not load. Reload the page and try again.");
      return;
    }

    var submit = form.querySelector("button[type=submit]");
    if (submit) {
      submit.disabled = true;
    }

    try {
      var wrapped = await window.PrefillCrypto.createWrappedKey(vaultPassphrase);
      form.querySelector("[data-vault-salt]").value = wrapped.salt;
      form.querySelector("[data-vault-iterations]").value = String(
        wrapped.iterations,
      );
      form.querySelector("[data-vault-iv]").value = wrapped.iv;
      form.querySelector("[data-vault-wrapped]").value = wrapped.wrapped;

      // The passphrases themselves must never be posted. The server only gets
      // the wrapped key and its KDF parameters.
      passphrase.removeAttribute("name");
      confirmation.removeAttribute("name");

      try {
        window.sessionStorage.setItem(
          "prefill.vault.key",
          window.PrefillCrypto.bytesToBase64(wrapped.rawKey),
        );
      } catch (error) {
        /* A locked-down browser will ask for the passphrase after login. */
      }

      submitting = true;
      HTMLFormElement.prototype.submit.call(form);
    } catch (error) {
      showError(error.message || "Encryption setup failed.");
      if (submit) {
        submit.disabled = false;
      }
    }
  });
})();
