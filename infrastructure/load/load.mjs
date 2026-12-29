// Load test against a running API with an empty, disposable database. It is its own
// identity provider (start the server with OIDC_ISSUER=http://127.0.0.1:8091).
// Use run.ps1; never point it at data that matters.
import { createServer } from 'node:http';
import { generateKeyPairSync, randomUUID, sign } from 'node:crypto';

const API = process.env.LOAD_API ?? 'http://127.0.0.1:8081';
const ISSUER = 'http://127.0.0.1:8091';
const SECONDS = Number(process.env.LOAD_SECONDS ?? 10);
const CONCURRENCY = Number(process.env.LOAD_CONCURRENCY ?? 50);
const ORDERS = Number(process.env.LOAD_ORDERS ?? 2000);

const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
const b64 = (value) => Buffer.from(JSON.stringify(value)).toString('base64url');
function token(sub, aud) {
  const now = Math.floor(Date.now() / 1000);
  const data = `${b64({ alg: 'ES256', kid: 'load', typ: 'JWT' })}.${b64({ iss: ISSUER, aud, sub, iat: now, exp: now + 3600 })}`;
  return `${data}.${sign('sha256', Buffer.from(data), { key: privateKey, dsaEncoding: 'ieee-p1363' }).toString('base64url')}`;
}
const idp = createServer((request, response) => {
  const body = request.url.startsWith('/.well-known')
    ? { issuer: ISSUER, jwks_uri: `${ISSUER}/jwks` }
    : { keys: [{ ...publicKey.export({ format: 'jwk' }), kid: 'load', alg: 'ES256', use: 'sig' }] };
  response.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(body));
});
await new Promise((done) => idp.listen(8091, '127.0.0.1', done));

const staff = token('load-admin', 'commerce-api');
const customer = token('load-customer', 'commerce-public');

async function call(path, { method = 'GET', as, body, key } = {}) {
  const headers = {};
  if (as) headers.authorization = `Bearer ${as}`;
  if (body) headers['content-type'] = 'application/json';
  if (key) headers['idempotency-key'] = key;
  const response = await fetch(API + path, { method, headers, body: body && JSON.stringify(body) });
  const text = await response.text();
  return { status: response.status, body: text && JSON.parse(text) };
}
async function must(path, options) {
  const result = await call(path, options);
  if (result.status >= 300) throw new Error(`${path}: ${result.status} ${JSON.stringify(result.body)}`);
  return result.body;
}
const create = (path, body, key) => must(path, { method: 'POST', as: staff, body, key });

async function pool(count, work) {
  let next = 0;
  await Promise.all(Array.from({ length: 20 }, async () => {
    while (next < count) await work(next++);
  }));
}

console.log('seeding…');
const product = await create('/admin/v1/products', {
  sku: 'LOAD-1', name: 'Load product', description: '', category_id: null, product_type: 'software',
  status: 'active', available: true, product_version: '1', documentation_url: '', website_visible: true, vat_rate: null,
});
const plan = await create('/admin/v1/plans', {
  product_id: product.id, name: 'Standard', billing: 'one_time', interval_count: 1, trial_days: 0, customer_id: null,
});
await create(`/admin/v1/plans/${plan.id}/prices`, { currency: 'EUR', amount: '19.99' });
const buyers = [];
await pool(200, async (i) => {
  buyers.push((await create('/admin/v1/customers', { kind: 'company', name: `Load ${i}`, status: 'active' })).id);
});
const items = [{ plan_id: plan.id, quantity: 1 }];
const staffOrder = (i) => ({ customer_id: buyers[i % buyers.length], currency: 'EUR', payment_method: 'bank_transfer', items });
await pool(ORDERS, (i) => create('/admin/v1/orders', staffOrder(i), randomUUID()));
await must('/public/v1/me', { method: 'POST', as: customer, body: { kind: 'person', name: 'Web', email: 'web@example.test' } });

const failures = [];
async function scenario(name, expected, request) {
  const times = [];
  const unexpected = {};
  const end = performance.now() + SECONDS * 1000;
  let n = 0;
  const started = performance.now();
  await Promise.all(Array.from({ length: CONCURRENCY }, async () => {
    while (performance.now() < end) {
      const from = performance.now();
      let status;
      try {
        status = (await request(n++)).status;
      } catch {
        status = 'network';
      }
      times.push(performance.now() - from);
      if (status !== expected) unexpected[status] = (unexpected[status] ?? 0) + 1;
    }
  }));
  const elapsed = (performance.now() - started) / 1000;
  times.sort((a, b) => a - b);
  const at = (q) => Math.round(times[Math.min(times.length - 1, Math.floor(times.length * q))]);
  if (Object.keys(unexpected).length) failures.push(`${name}: ${JSON.stringify(unexpected)}`);
  console.log(`| ${name} | ${Math.round(times.length / elapsed)} | ${at(0.5)} | ${at(0.95)} | ${at(0.99)} | ${Object.values(unexpected).reduce((a, b) => a + b, 0)} |`);
}

console.log(`\n| Scenario (${CONCURRENCY} concurrent, ${SECONDS} s) | req/s | p50 ms | p95 ms | p99 ms | errors |\n|---|---|---|---|---|---|`);
await scenario('public catalogue', 200, () => call('/public/v1/products'));
await scenario('licence check (unknown key)', 404, () =>
  call('/licensing/v1/verify', { method: 'POST', body: { key: 'VC-AAAAA-AAAAA-AAAAA-AAAAA-AAAAA', device_id: 'load-device-1' } }));
await scenario('admin dashboard', 200, () => call('/admin/v1/dashboard', { as: staff }));
await scenario('admin order list', 200, () => call('/admin/v1/orders', { as: staff }));
await scenario('admin metrics report', 200, () => call('/admin/v1/reports/metrics', { as: staff }));
await scenario('staff order creation', 201, (n) =>
  call('/admin/v1/orders', { method: 'POST', as: staff, body: staffOrder(n), key: randomUUID() }));
await scenario('website checkout (bank transfer)', 201, () =>
  call('/public/v1/checkout', { method: 'POST', as: customer, key: randomUUID(), body: { currency: 'EUR', payment_method: 'bank_transfer', items } }));

// The same order submitted many times at once must exist once.
const key = randomUUID();
const same = await Promise.all(Array.from({ length: CONCURRENCY }, () =>
  call('/admin/v1/orders', { method: 'POST', as: staff, body: staffOrder(0), key })));
const ids = new Set(same.filter((r) => r.status < 300).map((r) => r.body.id));
console.log(`\nSame idempotency key ×${CONCURRENCY}: ${ids.size} order(s) created, statuses ${[...new Set(same.map((r) => r.status))].join(', ')}`);
if (ids.size !== 1) failures.push('idempotency');

idp.close();
if (failures.length) console.log(`\nUNEXPECTED: ${failures.join(' ; ')}`);
process.exit(failures.length ? 1 : 0);
