const TODAY = "today.html";
const LAST_EMAIL = "habits.lastEmail";

const form = document.getElementById("form");
const email = document.getElementById("email");
const password = document.getElementById("password");
const error = document.getElementById("error");
const submit = document.getElementById("submit");

let busy = false;

// Storage can be blocked (private windows, browser settings): signing in
// still has to work, only without the email filled in next time.
function lastEmail() {
  try { return localStorage.getItem(LAST_EMAIL) ?? ""; } catch { return ""; }
}
function rememberEmail(value) {
  try { localStorage.setItem(LAST_EMAIL, value); } catch {}
}

function setBusy(value) {
  busy = value;
  // Not `disabled`, which would drop keyboard focus from the button.
  submit.setAttribute("aria-disabled", String(value));
  email.readOnly = value;
  password.readOnly = value;
}

function clearError() {
  error.textContent = "";
  password.removeAttribute("aria-invalid");
}

function showWrongPassword() {
  error.textContent = "That password doesn't match this email.";
  password.setAttribute("aria-invalid", "true");
  password.focus();
  password.select();
}

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  if (busy) return;

  setBusy(true);
  let signedIn;
  try {
    signedIn = await signIn(email.value, password.value);
  } catch {
    setBusy(false);
    clearError();
    error.textContent = "Couldn't sign in. Check your connection and try again.";
    return;
  }

  if (signedIn) {
    rememberEmail(email.value);
    location.assign(TODAY); // the spinner stays until Today loads
  } else {
    setBusy(false);
    showWrongPassword();
  }
});

email.addEventListener("input", clearError);
password.addEventListener("input", clearError);

document.getElementById("back").addEventListener("click", () => history.back());
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !event.isComposing) history.back();
});

// Coming back from Today can restore this page as it was left, mid-spinner.
window.addEventListener("pageshow", (event) => {
  if (event.persisted) {
    setBusy(false);
    password.value = "";
  }
});

if (!email.value) email.value = lastEmail();
