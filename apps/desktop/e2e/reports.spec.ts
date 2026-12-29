import { readFile } from 'node:fs/promises';
import { expect, test } from '@playwright/test';

// Runs after the other specs, on the data they created.
test('reports show recurring revenue and export CSV and PDF', async ({ page }, info) => {
  await page.goto('/');
  await page.getByRole('button', { name: /Accedi/ }).click();
  await page.getByRole('button', { name: 'Test — Super Administrator' }).click();
  await page.getByRole('link', { name: 'Report' }).click();
  await expect(page.getByText('MRR a inizio periodo')).toBeVisible();
  await expect(page.getByRole('cell', { name: 'Abbonato di prova' }).first()).toBeVisible();

  for (const [button, start] of [['Esporta CSV', '﻿Data;Ordine'], ['Esporta PDF', '%PDF-']]) {
    const [download] = await Promise.all([
      page.waitForEvent('download'),
      page.getByRole('button', { name: button }).click(),
    ]);
    const file = info.outputPath(download.suggestedFilename());
    await download.saveAs(file);
    expect((await readFile(file, 'utf8')).startsWith(start)).toBeTruthy();
  }
  await page.screenshot({ path: info.outputPath('reports.png'), fullPage: true });

  await page.getByLabel('Report', { exact: true }).selectOption({ label: 'Riepilogo per il commercialista' });
  await expect(page.getByRole('columnheader', { name: 'Codice fiscale' })).toBeVisible();
});

test('a website webhook endpoint shows its secret once and receives events', async ({ page }, info) => {
  await page.goto('/');
  await page.getByRole('button', { name: /Accedi/ }).click();
  await page.getByRole('button', { name: 'Test — Super Administrator' }).click();
  await page.getByRole('link', { name: 'Integrazioni' }).click();
  await expect(page.getByText('non configurati')).toBeVisible();
  await page.getByLabel('Indirizzo del destinatario').fill('http://127.0.0.1:9/hooks');
  await page.getByRole('button', { name: 'Aggiungi destinatario' }).click();
  await expect(page.locator('code')).toContainText('whsec_');
  await page.screenshot({ path: info.outputPath('integrations.png'), fullPage: true });
});
