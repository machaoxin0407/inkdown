import { chromium, expect } from '@playwright/test';

const browser = await chromium.launch({ channel: 'chrome', headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 1200, height: 820 } });
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.addInitScript(() => {
    if (!sessionStorage.seeded) {
      sessionStorage.seeded = '1';
      localStorage.setItem('inkdown.notebooks.root', 'C:/旧库');
      localStorage.setItem('inkdown.mode', 'notebooks');
      localStorage.setItem('inkdown.settings', JSON.stringify({ paths: ['C:/旧库/a.md'] }));
    }
    window.isTauri = true;
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' } },
      transformCallback: () => 1,
      invoke: async (cmd, args) => {
        if (cmd === 'list_drafts') return { drafts: [], warnings: [] };
        if (cmd === 'read_positions' || cmd === 'take_open_paths') return [];
        if (cmd === 'plugin:dialog|open') return 'C:/新库';
        if (cmd === 'notebook_open' || cmd === 'notebook_refresh') {
          const root = args.path || args.root;
          if (root === 'C:/旧库' && !sessionStorage.restored) {
            sessionStorage.tries = String(Number(sessionStorage.tries || 0) + 1);
            throw '系统找不到指定的文件。 (os error 2)';
          }
          return {
            root,
            revision: '1',
            pending: [],
            items: [],
            warnings: [],
            summaries: {},
            trash: [],
          };
        }
        if (cmd === 'read_document') throw '找不到路径 (os error 3)';
        return 1;
      },
    };
  });
  const button = (name) => page.getByRole('button', { name, exact: true });
  await page.goto('http://127.0.0.1:1420');
  for (const action of ['重试原路径', '打开已有笔记库', '忘记此路径']) {
    await page.locator('.prose h1').waitFor();
    await expect(button(action)).toBeEnabled();
    await page.reload();
    await page.locator('.prose h1').waitFor();
    await expect(page.locator('.error-banner')).toHaveCount(0);
    expect(await page.evaluate(() => sessionStorage.tries)).toBe('1');
    if (action === '重试原路径') await page.evaluate(() => (sessionStorage.restored = '1'));
    await button(action).click();
    await expect(button('重试原路径')).toHaveCount(0);
    expect(await page.evaluate(() => localStorage.getItem('inkdown.notebooks.root'))).toBe(
      action === '忘记此路径' ? null : action === '重试原路径' ? 'C:/旧库' : 'C:/新库',
    );
    await page.evaluate(() => sessionStorage.clear());
    await page.reload();
  }
  expect(errors).toEqual([]);
  console.log('Missing library restart, retry, relocation and forget passed.');
} finally {
  await browser.close();
}
