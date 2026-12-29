import { expect, test } from '@playwright/test';

test('from a new product to a confirmed order on the dashboard', async ({ page }, info) => {
  await page.goto('/');
  await page.getByRole('button', { name: /Accedi/ }).click();
  await page.getByRole('button', { name: 'Test — Super Administrator' }).click();

  await page.getByRole('link', { name: 'Catalogo' }).click();
  await page.locator('summary', { hasText: 'Nuovo prodotto' }).click();
  await page.getByLabel('SKU', { exact: true }).fill('SUITE-PRO');
  await page.getByLabel('Nome prodotto').fill('Suite Pro di prova');
  await page.getByLabel('Stato', { exact: true }).selectOption('active');
  await page.getByRole('button', { name: 'Crea prodotto' }).click();
  await expect(page.getByRole('heading', { name: 'Suite Pro di prova' })).toBeVisible();

  await page.getByLabel('Nome piano').fill('Perpetua');
  await page.getByRole('button', { name: 'Crea piano' }).click();
  await page.getByLabel('Nuovo prezzo per Perpetua').fill('19,99');
  await page.getByRole('button', { name: 'Imposta prezzo' }).click();
  await expect(page.getByText(/19,99\s€/).first()).toBeVisible();

  await page.locator('input[type=file]').setInputFiles({
    name: 'scheda.pdf', mimeType: 'application/pdf', buffer: Buffer.from('%PDF-1.7 prova'),
  });
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Scarica' }).click();
  expect((await download).suggestedFilename()).toBe('scheda.pdf');
  await page.screenshot({ path: info.outputPath('product.png'), fullPage: true });

  await page.getByRole('link', { name: 'Clienti' }).click();
  await page.locator('summary', { hasText: 'Nuovo cliente' }).click();
  await page.getByLabel('Ragione sociale').fill('Cliente di prova S.r.l.');
  await page.getByRole('button', { name: 'Crea cliente' }).click();
  await expect(page.getByRole('heading', { name: 'Cliente di prova S.r.l.' })).toBeVisible();

  // Ctrl+K finds the customer by name.
  await page.getByRole('link', { name: 'Ordini' }).click();
  await page.keyboard.press('Control+k');
  await page.getByLabel('Cerca sezioni, clienti e prodotti').fill('di prova');
  await page.getByRole('dialog').getByRole('button', { name: /Cliente di prova/ }).click();
  await expect(page.getByRole('heading', { name: 'Cliente di prova S.r.l.' })).toBeVisible();

  await page.getByRole('link', { name: 'Ordini' }).click();
  await page.getByRole('link', { name: 'Nuovo ordine' }).click();
  await page.getByLabel('Cliente', { exact: true }).selectOption({ label: 'Cliente di prova S.r.l.' });
  await page.getByLabel('Piano, riga 1').selectOption({ index: 1 });
  await page.getByLabel('Quantità').fill('3');
  await page.getByRole('button', { name: 'Calcola totali' }).click();
  // 3 x 19.99 + 22% VAT
  await expect(page.getByText(/73,16\s€/).first()).toBeVisible();
  await page.getByRole('button', { name: 'Crea ordine' }).click();
  await expect(page.getByRole('heading', { name: /ORD-\d{4}-000001/ })).toBeVisible();
  await page.getByRole('button', { name: 'Conferma' }).click();
  await expect(page.getByRole('button', { name: 'Segna evaso' })).toBeVisible();

  await page.getByRole('link', { name: 'Dashboard' }).click();
  await expect(page.getByText(/73,16\s€/).first()).toBeVisible();
  await page.screenshot({ path: info.outputPath('dashboard.png'), fullPage: true });
});
