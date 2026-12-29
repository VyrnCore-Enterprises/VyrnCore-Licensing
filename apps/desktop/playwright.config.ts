import { defineConfig } from '@playwright/test';

// Build the binaries first: cargo build --workspace
export default defineConfig({
  testDir: 'e2e',
  workers: 1,
  use: {
    baseURL: 'http://localhost:5173',
    // Use the browser already installed on the machine when one is named.
    channel: process.env.E2E_BROWSER_CHANNEL || undefined,
    viewport: { width: 1280, height: 800 },
  },
  webServer: [
    {
      command: '../../target/debug/commerce-dev-issuer'.replaceAll('/', process.platform === 'win32' ? '\\' : '/'),
      env: { APP_ENV: 'development' },
      url: 'http://127.0.0.1:8090/.well-known/openid-configuration',
    },
    { command: 'node e2e/start-api.mjs', url: 'http://127.0.0.1:8080/health/ready', timeout: 60_000 },
    { command: 'npm run dev', url: 'http://localhost:5173' },
  ],
});
