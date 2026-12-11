// STAND-IN: there is no backend yet. Replace the body of signIn with the real
// request and keep what it resolves to; the screen depends on nothing else.
//
//   true      signed in
//   false     the password doesn't match the email
//   (throws)  anything else: offline, server error
async function signIn(email, password) {
  await new Promise((resolve) => setTimeout(resolve, 900));
  return email === "ana@example.com" && password === "small-steps";
}
