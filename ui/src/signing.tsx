/** Signing in and out, which are forms, as they lead away from the page and back. */

export function SignIn() {
  return (
    <main className="welcome">
      <h1>Cabaret</h1>
      <form method="post" action="/sign-in">
        <input type="hidden" name="back" value={location.pathname + location.search} />
        <button className="primary">Sign in with GitHub</button>
      </form>
    </main>
  );
}

export function signOut() {
  // Whoever signs in next starts out as themselves.
  sessionStorage.clear();
  const form = document.createElement("form");
  form.method = "post";
  form.action = "/sign-out";
  document.body.append(form);
  form.submit();
}
