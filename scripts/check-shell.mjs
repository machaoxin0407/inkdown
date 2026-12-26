import { chromium, expect } from '@playwright/test';
import { mkdir } from 'node:fs/promises';

await mkdir('artifacts', { recursive: true });
const browser = await chromium.launch({ channel: 'chrome', headless: true });
try {
  const page = await browser.newPage({
    viewport: { width: 1200, height: 820 },
    colorScheme: 'light',
  });
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('http://127.0.0.1:1420');
  await page.locator('.prose h1').waitFor();
  await expect(page.locator('.toolbar')).toHaveCSS('height', '48px');
  await page.getByRole('button', { name: '快速打开', exact: true }).click();
  await expect(page.getByRole('dialog', { name: '快速打开' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await page.locator('.preview-scroll').hover();
  await page.mouse.wheel(0, 450);
  const progress = page.locator('.reading-track i');
  await expect(progress).toBeVisible();
  await expect(progress).toHaveCSS('height', '2px');
  for (const width of [1200, 1161, 1051, 921, 920, 760]) {
    await page.setViewportSize({ width, height: 720 });
    for (const selector of ['.toolbar', '.quick-access', '.statusbar']) {
      expect(
        await page.locator(selector).evaluate((el) => el.scrollWidth - el.clientWidth),
        selector + ' at ' + width,
      ).toBeLessThanOrEqual(1);
    }
    await expect(page.locator('.sidebar')).toBeVisible({ visible: width > 920 });
  }
  await page.setViewportSize({ width: 1200, height: 820 });
  await page.locator('.preview-scroll').evaluate((el) => (el.scrollTop = 0));
  await page.getByRole('button', { name: '大纲', exact: true }).click();
  await page.mouse.move(0, 0);
  await expect(page.locator('.statusbar')).toContainText(/[1-9][0-9,]* 字符/);
  await expect(progress).not.toBeVisible();
  await page.getByRole('button', { name: '分栏', exact: true }).click();
  await expect(page.locator('.cm-content')).toBeVisible();
  await expect(page.locator('.preview-panel')).toBeVisible();
  await page.screenshot({ path: 'artifacts/argus-split.png', animations: 'disabled' });
  await page.getByRole('button', { name: '阅读', exact: true }).click();
  await expect(page.locator('.cm-content')).toHaveCount(0);
  for (const colorScheme of ['light', 'dark']) {
    await page.emulateMedia({ colorScheme });
    await expect(page.locator('html')).toHaveAttribute('data-theme', colorScheme);
    await page.screenshot({
      path: 'artifacts/argus-' + colorScheme + '.png',
      animations: 'disabled',
    });
  }
  expect(errors).toEqual([]);
  console.log('Shell layout, quick open, progress and themes passed.');
} finally {
  await browser.close();
}
