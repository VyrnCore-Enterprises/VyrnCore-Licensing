/**
 * Development-only session for running the UI in a normal browser (and for E2E tests).
 * main.tsx imports it behind `import.meta.env.DEV`, so it is not part of release builds.
 */
import type { Session } from './session';

const ISSUER = 'http://127.0.0.1:8090';
const CLIENT_ID = 'commerce-desktop';
const TOKEN = 'dev.token';
const PENDING = 'dev.pkce';

const base64Url = (bytes: Uint8Array) =>
  btoa(String.fromCharCode(...bytes))
    .replaceAll('+', '-')
    .replaceAll('/', '_')
    .replaceAll('=', '');
const random = () => base64Url(crypto.getRandomValues(new Uint8Array(32)));
const redirectUri = () => `${location.origin}/`;

async function completeLogin() {
  const params = new URLSearchParams(location.search);
  const code = params.get('code');
  const pending = sessionStorage.getItem(PENDING);
  if (!code || !pending) return;
  const { state, verifier } = JSON.parse(pending) as { state: string; verifier: string };
  sessionStorage.removeItem(PENDING);
  history.replaceState(null, '', location.pathname + location.hash);
  if (params.get('state') !== state) return;
  const response = await fetch(`${ISSUER}/token`, {
    method: 'POST',
    body: new URLSearchParams({
      grant_type: 'authorization_code',
      code,
      client_id: CLIENT_ID,
      redirect_uri: redirectUri(),
      code_verifier: verifier,
    }),
  });
  if (!response.ok) throw new Error('Accesso di sviluppo non riuscito');
  const { access_token } = (await response.json()) as { access_token: string };
  sessionStorage.setItem(TOKEN, access_token);
}

export const browserSession: Session = {
  async isSignedIn() {
    await completeLogin();
    return sessionStorage.getItem(TOKEN) !== null;
  },
  async signIn() {
    const state = random();
    const verifier = random();
    const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(verifier));
    sessionStorage.setItem(PENDING, JSON.stringify({ state, verifier }));
    const query = new URLSearchParams({
      response_type: 'code',
      client_id: CLIENT_ID,
      redirect_uri: redirectUri(),
      state,
      code_challenge: base64Url(new Uint8Array(digest)),
      code_challenge_method: 'S256',
    });
    location.assign(`${ISSUER}/authorize?${query}`);
  },
  async signOut() {
    sessionStorage.removeItem(TOKEN);
  },
  async saveFile(fileName, contentType, dataBase64) {
    const bytes = Uint8Array.from(atob(dataBase64), (c) => c.charCodeAt(0));
    const url = URL.createObjectURL(new Blob([bytes], { type: contentType }));
    Object.assign(document.createElement('a'), { href: url, download: fileName }).click();
    URL.revokeObjectURL(url);
    return `File scaricato: ${fileName}`;
  },
  async request(method, path, body, idempotencyKey) {
    const response = await fetch(path, {
      method,
      headers: {
        authorization: `Bearer ${sessionStorage.getItem(TOKEN) ?? ''}`,
        ...(body === undefined ? {} : { 'content-type': 'application/json' }),
        ...(idempotencyKey ? { 'idempotency-key': idempotencyKey } : {}),
      },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    return { status: response.status, body: await response.json().catch(() => null) };
  },
};
