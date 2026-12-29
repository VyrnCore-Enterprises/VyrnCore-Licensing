import { type Page, expect, test } from '@playwright/test';

test.describe.configure({ mode: 'serial' });

async function signIn(page: Page, testUser: string) {
  await page.goto('/');
  await page.getByRole('button', { name: /Accedi/ }).click();
  await page.getByRole('button', { name: testUser }).click();
}

test('super administrator configures the company and enables a user', async ({ page }, info) => {
  await signIn(page, 'Test — Super Administrator');
  await expect(page.getByRole('heading', { name: 'Dashboard' })).toBeVisible();

  await page.getByRole('link', { name: 'Impostazioni' }).click();
  await page.getByLabel('Ragione sociale').fill('Azienda di prova');
  await page.getByRole('button', { name: 'Salva' }).click();
  await expect(page.getByLabel('Ragione sociale')).toHaveValue('Azienda di prova');

  await page.getByRole('tab', { name: 'Utenti e ruoli' }).click();
  await page.locator('summary', { hasText: 'Abilita un utente' }).click();
  await page.getByLabel('Nome').fill('Lettore di prova');
  await page.getByLabel('Email').fill('reader@example.test');
  await page.getByLabel(/subject/).fill('dev-read-only');
  await page.getByRole('button', { name: 'Abilita utente' }).click();
  await expect(page.getByRole('cell', { name: /reader@example.test/ })).toBeVisible();
  await page.screenshot({ path: info.outputPath('users.png'), fullPage: true });

  await page.getByRole('tab', { name: 'Audit log' }).click();
  await expect(page.getByText('settings.update')).toBeVisible();
  await expect(page.getByText('user.create')).toBeVisible();
});

test('read-only user cannot change anything', async ({ page }) => {
  await signIn(page, 'Test — Read Only');
  await page.getByRole('link', { name: 'Impostazioni' }).click();
  await expect(page.getByText('Sola lettura.')).toBeVisible();
  await expect(page.getByRole('tab', { name: 'Audit log' })).toHaveCount(0);
});

test('an identity that was never enabled is turned away', async ({ page }) => {
  await signIn(page, 'Test — Commerce Administrator');
  await expect(page.getByRole('alert')).toContainText('dev-commerce-admin');
});
