use std::fmt::Write as _;

use axum::response::{Html, IntoResponse, Response};

use crate::brand_assets::{FAVICON_SVG, WORDMARK};

const STYLE: &str = r#"
:root {
  --color-deep-teal: #006e75;
  --color-ink: #061d29;
  --color-mist: #425d6d;
  --color-hairline: #e5e7eb;
  --color-paper: #fff;
  --color-mint-glass: #b9ffe8;
  --color-plum: #4d0037;
  --color-blossom: #ffc3e6;
  font: 1rem/1.5 mint, system-ui, sans-serif;
  color: var(--color-ink);
  background: var(--color-paper);
}
* { box-sizing: border-box; }
body { margin: 0; }
header { border-bottom: 1px solid var(--color-hairline); padding: 16px 24px; }
header a { display: inline-block; vertical-align: middle; }
header img { display: block; max-width: 100%; }
main { width: min(100% - 32px, 32rem); margin: clamp(24px, 7vw, 64px) auto; }
.badge {
  display: table;
  margin: 0 auto 16px;
  padding: 4px 12px;
  border-radius: 9999px;
  background: var(--color-mint-glass);
  font-size: .875rem;
  font-weight: 500;
  text-align: center;
}
.card { padding: clamp(16px, 5vw, 24px); border: 1px solid var(--color-hairline); border-radius: 24px; }
h1 { margin: 0 0 16px; font: 400 clamp(2rem, 7vw, 2.875rem)/1.15 grenette, Georgia, serif; text-align: center; }
p { margin: 0 0 16px; }
.card > :last-child, form > :last-child { margin-bottom: 0; }
form { margin: 16px 0; }
.field { margin-bottom: 16px; }
label { display: block; margin-bottom: 4px; font-size: .875rem; font-weight: 500; }
input, button { border-radius: 8px; font: inherit; }
input { width: 100%; padding: 8px 12px; border: 1px solid var(--color-mist); color: inherit; background: var(--color-paper); }
button { padding: 12px 24px; border: 1px solid var(--color-deep-teal); color: var(--color-paper); background: var(--color-deep-teal); font-weight: 500; cursor: pointer; }
a { color: var(--color-deep-teal); text-underline-offset: .15em; }
:focus-visible { outline: 2px solid var(--color-deep-teal); outline-offset: 3px; }
.error, .secret { padding: 12px; border-radius: 8px; }
.error { color: var(--color-plum); background: var(--color-blossom); }
.secret { background: var(--color-mint-glass); }
code, dd { overflow-wrap: anywhere; }
dt { font-weight: 500; }
dd { margin: 0 0 16px; }
"#;

const EMAIL_FIELD: &str = r#"
<div class="field">
  <label for="platform-email">Correo electrónico</label>
  <input id="platform-email" name="email" type="email" autocomplete="username" autocapitalize="none" spellcheck="false" required>
</div>
"#;

const TOTP_FIELD: &str = r#"
<div class="field">
  <label for="platform-code">Código de la aplicación de autenticación (6 dígitos)</label>
  <input id="platform-code" name="code" type="text" inputmode="numeric" autocomplete="one-time-code" pattern="[0-9]{6}" required>
</div>
"#;

const UNAVAILABLE_TITLE: &str = "Administración no disponible";
const UNAVAILABLE_BODY: &str = r#"
<p>No se puede acceder a la administración de la plataforma en este momento.</p>
<p><a href="/admin">Volver a intentar</a></p>
"#;

fn push_text(html: &mut String, text: &str) {
    let mut start = 0;
    for (index, character) in text.char_indices() {
        let escaped = match character {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\'' => "&#39;",
            _ => continue,
        };
        html.push_str(&text[start..index]);
        html.push_str(escaped);
        start = index + 1;
    }
    html.push_str(&text[start..]);
}

fn page(title: &str, body: impl FnOnce(&mut String)) -> Response {
    let mut html = String::with_capacity(STYLE.len() + 2048);
    html.push_str(
        r#"<!doctype html>
<html lang="es-EC">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="form-action 'self'">
<title>"#,
    );
    push_text(&mut html, title);
    html.push_str(" · intermed.ec</title>\n<link rel=\"icon\" type=\"image/svg+xml\" href=\"");
    push_text(&mut html, FAVICON_SVG.as_str());
    html.push_str("\">\n<style>");
    html.push_str(STYLE);
    html.push_str(
        r#"</style>
</head>
<body>
<header>
  <a href="/" aria-label="intermed.ec — inicio"><img alt="" width="146" height="24" src=""#,
    );
    push_text(&mut html, WORDMARK.as_str());
    html.push_str(
        r#"">
  </a>
</header>
<main>
<p class="badge">Administración de la plataforma</p>
"#,
    );
    body(&mut html);
    html.push_str("</main>\n</body>\n</html>\n");
    Html(html).into_response()
}

fn heading(html: &mut String, title: &str) {
    html.push_str("<h1>");
    push_text(html, title);
    html.push_str("</h1>\n");
}

fn inline_error(html: &mut String, error: Option<&str>) {
    if let Some(error) = error {
        html.push_str(r#"<p class="error" role="alert">"#);
        push_text(html, error);
        html.push_str("</p>\n");
    }
}

pub(crate) fn setup(armed: bool, sealed: bool, error: Option<&str>) -> Response {
    let title = "Configurar la administración";
    page(title, |html| {
        heading(html, title);
        html.push_str(r#"<div class="card">"#);
        inline_error(html, error);
        if armed {
            html.push_str(
                r#"
<p>Ingresa el código de un solo uso que te entregó la persona a cargo de la instalación.</p>
<form method="post" action="/admin/setup">
  <div class="field">
    <label for="platform-setup-code">Código de instalación o recuperación</label>
    <input id="platform-setup-code" name="code" type="password" autocomplete="off" required>
  </div>
  <button type="submit">Continuar</button>
</form>
"#,
            );
        } else if sealed {
            html.push_str("<p>La configuración inicial ya se completó. Si necesitas recuperar el acceso, comunícate con la persona a cargo de la instalación.</p>\n");
        } else {
            html.push_str("<p>La configuración aún no está habilitada. Solicita un código a la persona a cargo de la instalación.</p>\n");
        }
        html.push_str(r#"<p><a href="/admin/login">Ir al inicio de sesión</a></p></div>"#);
    })
}

pub(crate) fn enroll(secret: &str, recovery: bool, error: Option<&str>) -> Response {
    let title = if recovery {
        "Recuperar el acceso"
    } else {
        "Crear la cuenta de administración"
    };
    page(title, |html| {
        heading(html, title);
        html.push_str(r#"<div class="card">"#);
        inline_error(html, error);
        if recovery {
            html.push_str("<p>Tu correo no cambiará. Crea una contraseña y configura una nueva clave en tu aplicación de autenticación.</p>\n");
        }
        html.push_str(
            r#"
<p>En tu aplicación de autenticación, agrega una cuenta basada en tiempo (TOTP) e ingresa esta clave manualmente. No la compartas.</p>
<p class="secret">Clave de configuración: <code id="platform-secret">"#,
        );
        push_text(html, secret);
        html.push_str(
            r#"</code></p>
<form method="post" action="/admin/setup/confirm">
"#,
        );
        if !recovery {
            html.push_str(EMAIL_FIELD);
        }
        html.push_str(
            r#"
  <div class="field">
    <label for="platform-password">Nueva contraseña</label>
    <input id="platform-password" name="password" type="password" autocomplete="new-password" required>
  </div>
"#,
        );
        html.push_str(TOTP_FIELD);
        html.push_str(r#"<button type="submit">Confirmar configuración</button></form></div>"#);
    })
}

pub(crate) fn login(error: Option<&str>) -> Response {
    let title = "Iniciar sesión";
    page(title, |html| {
        heading(html, title);
        html.push_str(r#"<div class="card">"#);
        inline_error(html, error);
        html.push_str(r#"<form method="post" action="/admin/login">"#);
        html.push_str(EMAIL_FIELD);
        html.push_str(
            r#"
  <div class="field">
    <label for="platform-password">Contraseña</label>
    <input id="platform-password" name="password" type="password" autocomplete="current-password" required>
  </div>
  <button type="submit">Continuar</button>
</form>
<p><a href="/admin/setup">Configurar o recuperar el acceso</a></p>
</div>
"#,
        );
    })
}

pub(crate) fn challenge(error: Option<&str>) -> Response {
    let title = "Verificar el inicio de sesión";
    page(title, |html| {
        heading(html, title);
        html.push_str(r#"<div class="card">"#);
        inline_error(html, error);
        html.push_str(
            r#"
<p>Abre tu aplicación de autenticación e ingresa el código vigente.</p>
<form method="post" action="/admin/login/verify">
"#,
        );
        html.push_str(TOTP_FIELD);
        html.push_str(
            r#"
  <button type="submit">Verificar e iniciar sesión</button>
</form>
<p><a href="/admin/login">Volver al inicio de sesión</a></p>
</div>
"#,
        );
    })
}

pub(crate) fn dashboard(email: &str, seconds_remaining: i64) -> Response {
    let title = "Panel de administración";
    page(title, |html| {
        write!(
            html,
            r#"<section class="card" id="platform-dashboard" data-seconds="{}" hidden>"#,
            seconds_remaining.max(0),
        )
        .expect("writing to a String cannot fail");
        heading(html, title);
        html.push_str("<dl><dt>Cuenta activa</dt><dd>");
        push_text(html, email);
        html.push_str(
            r#"</dd><dt>Conexión con la base de datos</dt><dd>Disponible</dd></dl>
<form method="post" action="/admin/logout">
  <button type="submit">Cerrar sesión</button>
</form>
</section>
<section class="card" id="platform-unavailable" tabindex="-1" hidden>
"#,
        );
        heading(html, UNAVAILABLE_TITLE);
        html.push_str(UNAVAILABLE_BODY);
        html.push_str(
            r#"</section>
<noscript>
  <p class="card">Habilita JavaScript para verificar la vigencia de tu sesión y acceder al panel.</p>
</noscript>
"#,
        );
        html.push_str(DASHBOARD_SCRIPT);
    })
}

pub(crate) fn unavailable() -> Response {
    page(UNAVAILABLE_TITLE, |html| {
        html.push_str(r#"<section class="card">"#);
        heading(html, UNAVAILABLE_TITLE);
        html.push_str(UNAVAILABLE_BODY);
        html.push_str("</section>\n");
    })
}

const DASHBOARD_SCRIPT: &str = r#"
<script>
(() => {
  const panel = document.getElementById('platform-dashboard');
  const unavailable = document.getElementById('platform-unavailable');
  const deadline = Number(panel.dataset.seconds) * 1000;
  const wallDeadline = Date.now() + deadline - performance.now();
  let request;
  let closed = false;

  function conceal() {
    panel.hidden = true;
    request?.abort();
    request = undefined;
  }

  function close() {
    closed = true;
    conceal();
    clearTimeout(expiry);
    clearInterval(poll);
  }

  function expire() {
    close();
    panel.remove();
    location.replace('/admin/login');
  }

  function fail() {
    close();
    panel.remove();
    unavailable.hidden = false;
    unavailable.focus();
  }

  function timeLeft() {
    return Math.min(deadline - performance.now(), wallDeadline - Date.now());
  }

  async function verify() {
    if (closed) return;
    if (timeLeft() <= 0) return expire();
    if (document.hidden || request) return;
    const controller = new AbortController();
    request = controller;
    const timeout = setTimeout(() => controller.abort(), 5000);
    try {
      const response = await fetch('/admin/status', {
        cache: 'no-store', credentials: 'same-origin', redirect: 'error', signal: controller.signal
      });
      if (request !== controller) return;
      if (response.status === 401 || timeLeft() <= 0) return expire();
      if (response.status !== 204) return fail();
      panel.hidden = document.hidden;
    } catch {
      if (request === controller) fail();
    } finally {
      clearTimeout(timeout);
      if (request === controller) request = undefined;
    }
  }

  const expiry = setTimeout(expire, Math.max(0, timeLeft()));
  const poll = setInterval(verify, 15000);
  addEventListener('pagehide', close);
  addEventListener('pageshow', event => {
    if (event.persisted) location.reload();
  });
  addEventListener('focus', () => {
    if (closed) return;
    panel.hidden = true;
    verify();
  });
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) conceal();
    else verify();
  });
  verify();
})();
</script>
"#;
