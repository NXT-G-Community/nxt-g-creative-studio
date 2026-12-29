// The three pages a person sees while connecting. No outside files, so they work under a strict content policy.
const esc = (text) => String(text ?? '').replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const LOGO = '<svg viewBox="0 0 28 28" width="40" height="40" aria-hidden="true"><rect x="8" y="2" width="13" height="3" rx="1.5" fill="#BD8E45"/><rect x="4" y="7" width="7" height="3" rx="1.5" fill="#B07389"/><rect x="4" y="12" width="7" height="3" rx="1.5" fill="#A8574A"/><rect x="4" y="17" width="7" height="3" rx="1.5" fill="#73659E"/><rect x="17" y="17" width="7" height="3" rx="1.5" fill="#4C7C95"/><rect x="8" y="22" width="14" height="3" rx="1.5" fill="#5E8770"/><rect x="14" y="12" width="10" height="3" rx="1.5" fill="currentColor"/></svg>';
const CSS = `
:root { color-scheme: light dark; --page: #F1EDE4; --card: #fff; --text: #17171B; --soft: #64625C; --line: #E3E0D8; --brand: #17171B; --onbrand: #fff; --hover: #37373F; --focus: #3A4DB5; }
@media (prefers-color-scheme: dark) { :root { --page: #17171B; --card: #1E1E23; --text: #F3F1EC; --soft: #B1AFA8; --line: #37373F; --brand: #F5F2EB; --onbrand: #17171B; --hover: #fff; --focus: #8E9CEB; } }
* { box-sizing: border-box; }
body { margin: 0; min-height: 100vh; display: grid; place-items: center; padding: 24px; background: var(--page); color: var(--text); font: 15px/24px "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif; }
main { width: 100%; max-width: 420px; padding: 36px 36px 28px; border: 1px solid var(--line); border-radius: 20px; background: var(--card); }
h1 { margin: 20px 0 8px; font-size: 24px; line-height: 30px; font-weight: 600; letter-spacing: -.02em; text-wrap: balance; }
p { margin: 0; color: var(--soft); } ul { margin: 20px 0; padding: 0; list-style: none; border-top: 1px solid var(--line); }
li { padding: 11px 0; border-bottom: 1px solid var(--line); } b { font-weight: 600; color: var(--text); }
.go { display: flex; gap: 10px; margin-top: 24px; } .go > * { flex: 1; }
button, a.button { display: block; min-height: 46px; padding: 10px 20px; border: 1px solid var(--line); border-radius: 23px; background: none; color: inherit; font: inherit; font-weight: 600; text-align: center; text-decoration: none; cursor: pointer; }
button.main, a.main { border-color: var(--brand); background: var(--brand); color: var(--onbrand); } button.main:hover, a.main:hover { background: var(--hover); }
:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; } small { display: block; margin-top: 18px; font-size: 13px; line-height: 20px; color: var(--soft); }`;
const page = (nonce, title, body, script = '') => `<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><meta name="robots" content="noindex"><title>${esc(title)}</title><style nonce="${nonce}">${CSS}</style></head>
<body><main>${LOGO}${body}</main>${script && `<script nonce="${nonce}">${script}</script>`}</body></html>`;

export const messagePage = (nonce, title, text) => page(nonce, title, `<h1>${esc(title)}</h1><p>${esc(text)}</p>`);

/** Penpot logs in on its own page, in a new tab. When the person comes back to this tab, it looks again. */
export const loginPage = (nonce, { client, penpot }) => page(nonce, 'Log in to Penpot', `<h1>Log in to Penpot first</h1><p>Then come back to this tab. It continues by itself and asks whether ${esc(client)} may connect.</p>
<div class="go"><a class="button main" href="${esc(penpot)}" target="_blank" rel="noopener">Open Penpot</a><a class="button" id="again" href="">I am logged in</a></div>`,
  "const again = () => location.reload(); document.getElementById('again').addEventListener('click', (e) => { e.preventDefault(); again(); }); let left = false; document.addEventListener('visibilitychange', () => { if (document.hidden) left = true; else if (left) again(); });");

export const consentPage = (nonce, { client, person, email, form, returnsTo, days }) => page(nonce, `Connect ${client}`, `<h1>Let ${esc(client)} work in your Penpot?</h1><p>You are logged in as <b>${esc(person)}</b>${email ? ` (${esc(email)})` : ''}.</p>
<ul><li>It can open, create and change the files you can open yourself.</li><li>It does not see your password.</li><li>You can end this in Penpot, under Integrations. Otherwise it ends after ${days} days.</li></ul>
<form method="post" action=""><input type="hidden" name="request" value="${esc(form)}"><div class="go"><button name="decision" value="deny">Cancel</button><button class="main" name="decision" value="allow">Allow</button></div></form>
<small>Allow this only if you have just started it yourself. You go back to ${esc(returnsTo)}.</small>`,
  "let sent = false; document.querySelector('form').addEventListener('submit', (e) => { if (sent) e.preventDefault(); sent = true; });");
