import { chromium, expect } from '@playwright/test';
import { mkdir, writeFile, readFile, chmod } from 'node:fs/promises';
import { resolve, join } from 'node:path';
import { spawn } from 'node:child_process';
const root = resolve('artifacts/notebooks-' + Date.now());
await mkdir(root, { recursive: true });
const lib = join(root, 'library'),
  firstUse = join(root, 'first-use'),
  sources = join(root, 'sources');
await mkdir(lib);
await mkdir(sources);
const results = [],
  errors = [];
let browser, page, child;
const call = (command, args) =>
  page.evaluate(({ command, args }) => window.__TAURI_INTERNALS__.invoke(command, args), {
    command,
    args,
  });
const picks = (...values) => page.evaluate((values) => window.__picks.push(...values), values);
const reloadLibrary = () => call('notebook_refresh', { root: lib });
const disk = (path) =>
  readFile(path, 'utf8').catch((e) => {
    if (e.code === 'ENOENT') return '';
    throw e;
  });
const check = async (name, work) => {
  try {
    await work();
    results.push({ name, passed: true });
    console.log('PASS', name);
  } catch (e) {
    results.push({ name, passed: false, error: String(e) });
    await page?.screenshot({ path: join(root, 'failure.png') }).catch(() => {});
    throw e;
  }
};
async function submitName(name) {
  const form = page.locator('.notebook-quick-create');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await form.locator('input').fill(name);
  await form.locator('input').press('Enter');
  await expect(form).not.toBeVisible();
}
async function confirmAction(name) {
  const dialog = page.getByRole('dialog', { name, exact: true });
  await expect(dialog).toBeVisible();
  await dialog.getByRole('button', { name: '确定', exact: true }).click();
  await expect(dialog).not.toBeVisible();
  await expect(page.locator('main')).not.toHaveAttribute('inert', '');
}
try {
  child = spawn(
    resolve(process.env.INKDOWN_TEST_BINARY || 'src-tauri/target/debug/inkdown.exe'),
    [],
    {
      windowsHide: true,
      stdio: 'ignore',
      env: {
        ...process.env,
        INKDOWN_DATA_DIR: join(root, 'data'),
        WEBVIEW2_USER_DATA_FOLDER: join(root, 'profile'),
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9237',
      },
    },
  );
  for (let i = 0; i < 150; i++) {
    try {
      browser = await chromium.connectOverCDP('http://127.0.0.1:9237');
      break;
    } catch {
      await new Promise((r) => setTimeout(r, 200));
    }
  }
  if (!browser) throw Error('Desktop launch failed');
  page = browser.contexts()[0].pages()[0];
  page.setDefaultTimeout(9000);
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.locator('.prose h1').waitFor({ timeout: 35000 });
  await page.evaluate(() => {
    window.__picks = [];
    const original = window.fetch.bind(window);
    window.fetch = (url, options) =>
      decodeURIComponent(String(url)).includes('plugin:dialog|')
        ? Promise.resolve(
            new Response(JSON.stringify(window.__picks.shift() ?? null), {
              headers: { 'Content-Type': 'application/json', 'Tauri-Response': 'ok' },
            }),
          )
        : original(url, options);
  });
  await check(
    'first-use quick creation needs only a name or Enter, supports cancel and templates',
    async () => {
      await page.locator('.notebook-entry').click();
      await mkdir(firstUse);
      await picks(firstUse);
      await page.getByRole('button', { name: '创建笔记库', exact: true }).click();
      await expect(page.locator('.notebook-quick-create input')).toBeFocused();
      await page.locator('.notebook-quick-create input').press('Escape');
      expect((await call('notebook_refresh', { root: firstUse })).items).toHaveLength(0);
      await page.keyboard.press('Control+n');
      await submitName('');
      await expect(page.locator('.tab.active')).toContainText('未命名笔记.md');
      await expect(page.locator('.cm-content')).toBeFocused();
      await page.locator('.cm-content').fill('第一份记录');
      await expect.poll(() => disk(join(firstUse, '我的笔记/未命名笔记.md'))).toBe('第一份记录');
      await page.keyboard.press('Control+n');
      await submitName('');
      await expect(page.locator('.tab.active')).toContainText('未命名笔记 (1).md');
      expect(await disk(join(firstUse, '我的笔记/未命名笔记.md'))).toBe('第一份记录');
      await page.getByLabel('笔记本目录操作').click();
      await page.getByRole('button', { name: '模板新建', exact: true }).click();
      await submitName('概念');
      await expect(page.locator('.tab.active')).toContainText('概念.md');
      await expect(page.locator('.cm-content')).toContainText('## 我的理解');
      await page.screenshot({ path: join(root, 'quick-create-result.png') });
    },
  );
  await check('link picker cannot write into another tab and works from trash view', async () => {
    await page.getByLabel('插入', { exact: true }).click();
    await expect(page.locator('.document-meta .directory-actions button')).toHaveText([
      '网页链接', '笔记链接', '图片', '表格',
    ]);
    await page.getByRole('button', { name: '笔记链接', exact: true }).click();
    await page.getByRole('tab', { name: '未命名笔记 (1).md' }).click();
    await expect(page.getByText('取消插入链接')).toHaveCount(0);
    await page.getByRole('button', { name: /回收站 \(0\)/ }).click();
    await page.getByLabel('插入', { exact: true }).click();
    await page.getByRole('button', { name: '笔记链接', exact: true }).click();
    await expect(page.getByRole('textbox', { name: '搜索笔记' })).toBeFocused();
    await page.locator('.note-result').filter({ hasText: '概念' }).click();
    await expect(page.locator('.cm-content')).toContainText('[概念](<%E6%A6%82%E5%BF%B5.md>)');
  });
  await check(
    'reusing a trashed name and restoring elsewhere keeps both notes independent',
    async () => {
      const path = join(firstUse, '我的笔记/未命名笔记.md');
      await page.getByLabel('管理 未命名笔记', { exact: true }).click();
      await page.locator('.directory-menu[open]').getByText('移入回收站').click();
      await confirmAction('移入回收站？');
      await expect(page.getByRole('button', { name: '新建笔记', exact: true })).toBeEnabled();
      await page.keyboard.press('Control+n');
      await submitName('');
      await expect(page.locator('.tab.active')).toContainText('未命名笔记.md');
      await page.locator('.cm-content').fill('替代内容');
      await expect.poll(() => disk(path)).toBe('替代内容');
      await page.getByRole('button', { name: /回收站 \(1\)/ }).click();
      await page.getByText('恢复到…').click();
      const dialog = page.getByRole('dialog', { name: '笔记管理' });
      await dialog.getByLabel('名称', { exact: true }).fill('旧记录');
      await dialog.getByText('确定').click();
      await confirmAction('恢复笔记？');
      await expect.poll(() => disk(join(firstUse, '我的笔记/旧记录.md'))).toBe('第一份记录');
      await expect(page.locator('.tab.active')).toContainText('未命名笔记.md');
      await expect(page.locator('.cm-content')).toBeEditable();
      await page.locator('.cm-content').fill('新记录继续编辑');
      await expect.poll(() => disk(path)).toBe('新记录继续编辑');
      expect(await disk(join(firstUse, '我的笔记/旧记录.md'))).toBe('第一份记录');
    },
  );
  await check(
    'closing after undo waits for an in-flight save and persists the final text',
    async () => {
      const path = join(firstUse, '我的笔记/未命名笔记.md');
      const editor = page.locator('.cm-content');
      await page.evaluate(() => {
        const original = window.fetch.bind(window);
        window.fetch = async (url, options) => {
          if (decodeURIComponent(String(url)).includes('save_document')) {
            window.fetch = original;
            await new Promise((resolve) => {
              window.__releaseWrite = resolve;
            });
          }
          return original(url, options);
        };
      });
      await editor.press('Control+End');
      await page.keyboard.type(' temporarily');
      await page.waitForFunction(() => !!window.__releaseWrite);
      await editor.press('Control+z');
      await expect(editor).toHaveText('新记录继续编辑');
      await page.getByRole('button', { name: '关闭 未命名笔记.md', exact: true }).click();
      await page.evaluate(() => window.__releaseWrite());
      await expect(
        page.getByRole('button', { name: '关闭 未命名笔记.md', exact: true }),
      ).toHaveCount(0);
      expect(await disk(path)).toBe('新记录继续编辑');
    },
  );
  await check(
    'one unreadable file does not hide matches or leave stale search results',
    async () => {
      const book = join(firstUse, '我的笔记');
      await writeFile(join(book, '无法读取.md'), Buffer.from([0xff, 0xff]));
      await writeFile(join(book, '有效笔记.md'), '独特的检索样本');
      await page.getByLabel('笔记本目录操作').click();
      await page.getByRole('button', { name: '刷新', exact: true }).click();
      await expect(page.locator('.note-row').filter({ hasText: '有效笔记' })).toBeVisible();
      const search = page.getByRole('textbox', { name: '搜索笔记' });
      await search.fill('概念');
      await expect(page.locator('.note-result strong').filter({ hasText: '概念' })).toBeVisible();
      await search.fill('独特的检索样本');
      await expect(page.locator('.note-result strong')).toHaveText(['有效笔记']);
      await expect(page.getByText(/1 篇笔记无法读取正文/)).toBeVisible();
      await search.fill('');
    },
  );
  await check('Chinese composition is not written until committed', async () => {
    await page.keyboard.press('Control+n');
    await submitName('输入法');
    const editor = page.locator('.cm-content');
    await expect(editor).toBeFocused();
    const cdp = await page.context().newCDPSession(page);
    try {
      const file = join(firstUse, '我的笔记/输入法.md');
      await cdp.send('Input.imeSetComposition', {
        text: 'zhongwen',
        selectionStart: 8,
        selectionEnd: 8,
      });
      await expect(editor).toContainText('zhongwen');
      await page.waitForTimeout(2500);
      expect(await readFile(file, 'utf8')).toBe('');
      await cdp.send('Input.insertText', { text: '中文记录' });
      await expect.poll(() => disk(file), { timeout: 7500 }).toBe('中文记录');
    } finally {
      await cdp.detach();
    }
  });
  await check(
    'a delayed image drop stays with the initiating note after switching tabs',
    async () => {
      await page.locator('.cm-content').evaluate((el) => {
        const original = window.fetch.bind(window);
        window.fetch = async (url, options) => {
          if (decodeURIComponent(String(url)).includes('notebook_attachment')) {
            window.fetch = original;
            await new Promise((resolve) => {
              window.__releaseImage = resolve;
            });
          }
          return original(url, options);
        };
        const dt = new DataTransfer();
        dt.items.add(
          new File(
            ['<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>'],
            '示意.svg',
            { type: 'image/svg+xml' },
          ),
        );
        el.dispatchEvent(
          new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }),
        );
      });
      await page.waitForFunction(() => !!window.__releaseImage);
      await page.getByRole('tab', { name: '概念.md' }).click();
      await expect(page.locator('.cm-content')).toContainText('我的理解');
      await page.evaluate(() => window.__releaseImage());
      await expect
        .poll(() => disk(join(firstUse, '我的笔记/输入法.md')))
        .toContain('中文记录![图片](<../assets/');
      await expect(page.locator('.cm-content')).not.toContainText('![图片]');
      expect(await disk(join(firstUse, '我的笔记/概念.md'))).not.toContain('![图片]');
    },
  );
  await check('switching libraries resets the creation context', async () => {
    await picks(lib);
    await page.getByLabel('笔记本目录操作').click();
    await page.getByRole('button', { name: '创建另一个笔记库', exact: true }).click();
    await expect(page.locator('.notebook-quick-create')).toBeVisible();
  });
  await check('create library, notebook, chapter and note through the desktop UI', async () => {
    await page.getByRole('button', { name: '新建笔记本', exact: true }).click();
    await submitName('计算机网络');
    await page.getByLabel('管理 计算机网络', { exact: true }).click();
    await page.getByRole('button', { name: '新建章节', exact: true }).click();
    await submitName('传输层');
    await page.getByRole('button', { name: '新建笔记', exact: true }).click();
    await page.getByRole('button', { name: '计算机网络', exact: true }).click();
    await expect(page.locator('.notebook-quick-create small')).toContainText('计算机网络 ·');
    await page
      .locator('.notebook-tree')
      .getByRole('button', { name: '传输层', exact: true })
      .click();
    await expect(page.locator('.notebook-quick-create small')).toContainText('计算机网络/传输层');
    await page.locator('.notebook-quick-create input').press('Escape');
    await page.getByRole('button', { name: '在 传输层 新建笔记' }).click();
    await expect(page.locator('.notebook-quick-create input')).toBeFocused();
    await submitName('三次握手');
    await expect(page.locator('.cm-content')).toBeVisible();
    await page
      .locator('.cm-content')
      .fill('# 三次握手\n\n我的理解：连接需要双方确认。\n\n[资料](https://example.com/tcp)');
    await expect
      .poll(() => readFile(join(lib, '计算机网络/传输层/三次握手.md'), 'utf8'))
      .toContain('双方确认');
    await expect(page.locator('.note-save-status')).toHaveText('已保存');
    await expect(page.locator('.sidebar')).toHaveCSS('width', '280px');
    await expect(page.locator('.note-row.selected')).toHaveCount(1);
    await page.getByRole('button', { name: '阅读', exact: true }).click();
    await expect(page.locator('.editor-panel')).toHaveCount(0);
    await expect(page.locator('.prose h1')).toHaveText('三次握手');
    await page.screenshot({ path: join(root, 'single-directory.png'), scale: 'css' });
    await page.getByRole('button', { name: '编辑', exact: true }).click();
    await expect(page.locator('.preview-panel')).toBeHidden();
    await expect(page.locator('.cm-content')).toContainText('双方确认');
    await page.getByRole('button', { name: '分栏', exact: true }).click();
    await expect(page.locator('.preview-panel')).toBeVisible();
    await expect(page.locator('.editor-panel')).toBeVisible();
  });
  await check('second notebook, quick note switching and scoped search', async () => {
    await page.getByRole('button', { name: '新建笔记本', exact: true }).click();
    await submitName('复习');
    await page.getByRole('button', { name: '新建笔记', exact: true }).click();
    await submitName('索引');
    await expect(page.locator('.tab.active')).toContainText('索引.md');
    await expect(page.locator('.cm-content')).toBeEmpty();
    await page
      .locator('.cm-content')
      .fill('# 索引\n\n[三次握手](../计算机网络/传输层/三次握手.md#三次握手)\n\n记忆口诀');
    await expect(page.locator('.cm-content')).toContainText('记忆口诀');
    await page.locator('.note-row .tree-row').filter({ hasText: '三次握手' }).click();
    await expect.poll(() => readFile(join(lib, '复习/索引.md'), 'utf8')).toContain('记忆口诀');
    await expect(page.locator('.cm-content')).toContainText('双方确认');
    await page.getByRole('textbox', { name: '搜索笔记', exact: true }).fill('记忆口诀');
    await expect(page.locator('.note-result')).toContainText('索引');
    await page.locator('.note-result').click();
    await expect(page.locator('.tab.active')).toContainText('索引.md');
    await page.getByRole('textbox', { name: '搜索笔记', exact: true }).fill('');
    await expect(page.locator('.notebook-tree .target .tree-row')).toHaveText('复习');
    await page.locator('.prose a').filter({ hasText: '三次握手' }).click();
    await expect(page.locator('.notebook-tree .target .tree-row')).toHaveText('传输层');
    await page.keyboard.press('Control+n');
    await expect(page.locator('.notebook-quick-create small')).toContainText('计算机网络/传输层');
    await page.locator('.notebook-quick-create input').press('Escape');
  });
  await check(
    'single directory remembers collapsed chapters and keyboard search reopens the sidebar',
    async () => {
      const chapter = page
        .locator('.notebook-tree')
        .getByRole('button', { name: '传输层', exact: true });
      await chapter.click();
      await expect(page.locator('.note-row .tree-row').filter({ hasText: '三次握手' })).toHaveCount(
        0,
      );
      await page.locator('.side-switch').getByText('文件').click();
      await page.locator('.notebook-entry').click();
      await expect(chapter).toHaveAttribute('aria-expanded', 'false');
      await page.locator('.breadcrumb').getByText('传输层').click();
      await expect(chapter).toHaveAttribute('aria-expanded', 'true');
      await page.keyboard.press('Control+b');
      await expect(page.locator('.sidebar')).toBeHidden();
      await page.keyboard.press('Control+Shift+f');
      await expect(page.getByRole('textbox', { name: '搜索笔记' })).toBeFocused();
    },
  );
  await check(
    'clipboard image stored in the library with a portable relative reference',
    async () => {
      await page.locator('.cm-content').evaluate((el) => {
        const data = new DataTransfer();
        data.items.add(
          new File(
            [
              '<svg xmlns="http://www.w3.org/2000/svg" width="160" height="70"><rect width="160" height="70" fill="#68866f"/></svg>',
            ],
            '示意.svg',
            { type: 'image/svg+xml' },
          ),
        );
        el.dispatchEvent(
          new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }),
        );
      });
      await expect
        .poll(() => readFile(join(lib, '计算机网络/传输层/三次握手.md'), 'utf8'))
        .toContain('../../assets/');
      await expect(page.locator('.prose img')).toHaveCount(1);
    },
  );
  await check('renamed chapter links are usable as soon as the operation completes', async () => {
    await page.getByRole('tab', { name: '索引.md' }).click();
    await expect(page.locator('.prose a')).toContainText('三次握手');
    await page.getByLabel('管理 传输层', { exact: true }).click();
    await page.locator('.directory-menu[open]').getByText('重命名或移动').click();
    const dialog = page.getByRole('dialog', { name: '笔记管理' });
    await dialog.getByLabel('名称', { exact: true }).fill('传输层协议');
    await dialog.getByText('确定').click();
    await confirmAction('整理笔记位置与名称？');
    await expect(page.getByRole('button', { name: '新建笔记', exact: true })).toBeEnabled();
    await page.locator('.prose a').filter({ hasText: '三次握手' }).click();
    await expect(page.locator('.tab.active')).toContainText('三次握手.md');
    await expect(page.locator('.notebook-tree .target .tree-row')).toHaveText('传输层协议');
    await expect(page.locator('.prose img')).toBeVisible();
    await expect(page.locator('.error-banner')).toHaveCount(0);
  });
  await check(
    'move a note across notebooks updates outgoing pictures and incoming links',
    async () => {
      const l = await reloadLibrary(),
        book = l.items.find((i) => i.name === '复习');
      await page.getByLabel('管理 三次握手', { exact: true }).click();
      await page.getByRole('button', { name: '重命名或移动', exact: true }).last().click();
      const dialog = page.getByRole('dialog', { name: '笔记管理' });
      await dialog.getByLabel('位置', { exact: true }).selectOption(book.id);
      await dialog.getByRole('button', { name: '确定', exact: true }).click();
      await confirmAction('整理笔记位置与名称？');
      await expect.poll(() => disk(join(lib, '复习/三次握手.md'))).toContain('](<../assets/');
      await expect
        .poll(() => disk(join(lib, '复习/索引.md')))
        .toContain('](%E4%B8%89%E6%AC%A1%E6%8F%A1%E6%89%8B.md#三次握手)');
      await expect(page.locator('.notebook-tree .target .tree-row')).toHaveText('复习');
      await expect(page.locator('.note-row')).toHaveCount(2);
    },
  );
  await check(
    'copy import markdown, shared image and cross-file links without changing originals',
    async () => {
      const first = '![图][figure]\n\n[另一份](<参考 B.md#说明>)\n\n[figure]: <图 1.svg> "说明"';
      await writeFile(
        join(sources, '图 1.svg'),
        '<svg xmlns="http://www.w3.org/2000/svg" width="120" height="40"><text x="2" y="20">图解</text></svg>',
      );
      await writeFile(join(sources, '参考 A.md'), first);
      await writeFile(join(sources, '参考 B.md'), '# 说明\n\n[另一份](<参考 A.md>)');
      await picks([join(sources, '参考 A.md'), join(sources, '参考 B.md')]);
      await page.getByLabel('笔记本目录操作').click();
      await page.getByRole('button', { name: '导入 Markdown', exact: true }).click();
      await confirmAction('复制导入 Markdown');
      await expect.poll(() => disk(join(lib, '复习/参考 A.md'))).toContain('../assets/');
      expect(await readFile(join(sources, '参考 A.md'), 'utf8')).toBe(first);
      await expect.poll(() => disk(join(lib, '复习/参考 B.md'))).toContain('[另一份](<参考 A.md>)');
    },
  );
  await check('trash and restore a note preserve its ID and do not delete images', async () => {
    const before = await reloadLibrary(),
      note = before.items.find((i) => i.name === '参考 A');
    await page.getByLabel('管理 参考 A', { exact: true }).click();
    await page
      .locator('.note-row')
      .filter({ hasText: '参考 A' })
      .getByRole('button', { name: '移入回收站', exact: true })
      .click();
    await confirmAction('移入回收站？');
    await page.getByRole('button', { name: /回收站 \(1\)/ }).click();
    await page.getByRole('button', { name: '恢复原位置', exact: true }).click();
    await confirmAction('恢复笔记？');
    await expect.poll(async () => (await reloadLibrary()).trash.length).toBe(0);
    expect((await reloadLibrary()).items.find((i) => i.name === '参考 A').id).toBe(note.id);
  });
  await check('external conflict preserves disk and unsaved editor content', async () => {
    await page.getByRole('button', { name: '返回目录' }).click();
    await page.locator('.note-row .tree-row').filter({ hasText: '三次握手' }).click();
    await expect(page.locator('.cm-content')).toBeFocused();
    await page.locator('.cm-content').fill('# 我的修改');
    await writeFile(join(lib, '复习/三次握手.md'), '# 外部修改');
    await expect(page.locator('.external-banner')).toBeVisible();
    await expect(page.locator('.cm-content')).toContainText('我的修改');
    expect(await readFile(join(lib, '复习/三次握手.md'), 'utf8')).toBe('# 外部修改');
    await page
      .locator('.external-banner')
      .getByRole('button', { name: '重新加载', exact: true })
      .click();
    await page.getByRole('button', { name: '放弃修改', exact: true }).click();
    await expect(page.locator('.cm-content')).toContainText('外部修改');
  });
  await check(
    'read-only notes keep a recoverable draft and never overwrite newer disk content',
    async () => {
      const path = join(lib, '复习/三次握手.md');
      await chmod(path, 0o444);
      try {
        await page.locator('.cm-content').fill('本地只读草稿');
        await expect(page.locator('.note-save-status')).toContainText('保存失败');
        await expect
          .poll(async () => (await call('list_drafts')).drafts.map((d) => d.content))
          .toContain('本地只读草稿');
        expect(await disk(path)).toBe('# 外部修改');
      } finally {
        await chmod(path, 0o666);
      }
      await writeFile(path, '# 磁盘新版本');
      await page.reload();
      await page.getByRole('button', { name: '恢复所选' }).click();
      await expect(page.locator('.cm-content')).toContainText('本地只读草稿');
      await expect(page.locator('.external-banner')).toBeVisible();
      await page.waitForTimeout(2300);
      expect(await disk(path)).toBe('# 磁盘新版本');
      await page.locator('.external-banner').getByText('重新加载').click();
      await page.getByRole('button', { name: '放弃修改' }).click();
      await expect(page.locator('.cm-content')).toContainText('磁盘新版本');
      await expect.poll(async () => (await call('list_drafts')).drafts.length).toBe(0);
    },
  );
  await check(
    'reload restores library and selected notebook with usable Markdown files',
    async () => {
      await page.screenshot({ path: join(root, 'notebooks-desktop.png') });
      await page.reload();
      await expect(page.locator('.notebook-tree')).toBeVisible();
      expect((await reloadLibrary()).items.filter((i) => i.kind === 'notebook')).toHaveLength(2);
      await expect(page.locator('.notebook-tree .target .tree-row')).toHaveText('复习');
      await expect(page.locator('.note-row')).toHaveCount(4);
      await page.screenshot({ path: join(root, 'notebooks-restored.png') });
    },
  );
  await check('drag sorting and notebook colors persist in metadata', async () => {
    const first = page
      .locator('.note-row')
      .filter({ has: page.locator('.tree-row .truncate', { hasText: /^索引$/ }) });
    const last = page
      .locator('.note-row')
      .filter({ has: page.locator('.tree-row .truncate', { hasText: /^参考 B$/ }) });
    await last.dragTo(first);
    await expect
      .poll(async () => {
        const l = await reloadLibrary(),
          b = l.items.find((i) => i.name === '复习');
        return l.items
          .filter((i) => i.kind === 'note' && i.parent === b.id)
          .sort((a, b) => a.order - b.order)[0]?.name;
      })
      .toBe('参考 B');
    await last.dragTo(first);
    await expect(page.locator('.note-row .tree-row').first()).toHaveText('索引');
    await page.getByLabel('管理 复习', { exact: true }).click();
    await page
      .locator('.directory-menu[open]')
      .getByRole('button', { name: '颜色 #6285a8', exact: true })
      .click();
    await expect
      .poll(async () => (await reloadLibrary()).items.find((i) => i.name === '复习').color)
      .toBe('#6285a8');
  });
  await check('narrow windows collapse navigation and dark mode remains readable', async () => {
    await page.setViewportSize({ width: 800, height: 700 });
    await expect(page.locator('.note-save-status')).toBeVisible();
    await page.getByRole('button', { name: '阅读', exact: true }).click();
    await expect(page.getByLabel('插入', { exact: true })).toHaveCount(0);
    await page.getByRole('button', { name: '分栏', exact: true }).click();
    await page.getByLabel('插入', { exact: true }).click();
    await expect(page.getByRole('button', { name: '笔记链接', exact: true })).toBeInViewport();
    await page.keyboard.press('Escape');
    await expect(page.locator('.sidebar')).toBeHidden();
    await page.getByRole('button', { name: '切换侧边栏', exact: true }).click();
    await expect(page.locator('.notebook-tree')).toBeVisible();
    await expect(page.locator('main')).toHaveCSS('width', '800px');
    await page.screenshot({ path: join(root, 'notebooks-narrow.png') });
    await page.locator('.note-row .tree-row').filter({ hasText: '索引' }).click();
    await expect(page.locator('.sidebar')).toBeHidden();
    await page.setViewportSize({ width: 1200, height: 820 });
    await page.emulateMedia({ colorScheme: 'dark' });
    await expect
      .poll(() =>
        page
          .locator('.note-row:not(.selected) .tree-row')
          .first()
          .evaluate((el) => getComputedStyle(el).color),
      )
      .toBe('rgb(221, 227, 218)');
    await page.screenshot({ path: join(root, 'notebooks-dark.png') });
    await page.emulateMedia({ colorScheme: 'light' });
  });
  await check(
    'partial structure writes are recoverable and never overwrite later edits',
    async () => {
      let l = await reloadLibrary();
      const book = l.items.find((i) => i.name === '复习');
      for (const [name, content] of [
        ['恢复目标', '# 目标'],
        ['恢复引用', '[目标](恢复目标.md)'],
      ])
        l = await call('notebook_create', {
          root: lib,
          expected: l.revision,
          parent: book.id,
          kind: 'note',
          name,
          content,
        });
      const note = l.items.find((i) => i.name === '恢复目标'),
        ref = join(lib, '复习/恢复引用.md');
      const d = await call('read_document', { path: ref });
      const plan = await call('notebook_prepare', {
        root: lib,
        expected: l.revision,
        itemId: note.id,
        action: 'move',
        parent: book.id,
        name: '恢复后',
      });
      await chmod(ref, 0o444);
      try {
        const outcome = await call('notebook_execute', {
          root: lib,
          planId: plan.id,
          edits: [
            {
              path: '复习/恢复引用.md',
              expected: d.fingerprint,
              content: '[目标](恢复后.md)',
              bom: false,
              newline: 'LF',
            },
          ],
        });
        expect(outcome.complete).toBe(false);
        expect(outcome.errors).toHaveLength(1);
        expect((await reloadLibrary()).pending).toContain(plan.id);
      } finally {
        await chmod(ref, 0o666);
      }
      await writeFile(ref, '# 后来的外部编辑');
      const conflict = await call('notebook_recover', {
        root: lib,
        operation: plan.id,
        acceptCurrent: false,
      });
      expect(conflict.complete).toBe(false);
      expect(await readFile(ref, 'utf8')).toBe('# 后来的外部编辑');
      const result = await call('notebook_recover', {
        root: lib,
        operation: plan.id,
        acceptCurrent: true,
      });
      expect(result.complete).toBe(true);
      expect(await readFile(ref, 'utf8')).toBe('# 后来的外部编辑');
      expect((await reloadLibrary()).items.find((i) => i.id === note.id).name).toBe('恢复后');
    },
  );
  await check(
    'metadata rebuild preserves Markdown and refuses nested chapters or stale versions',
    async () => {
      const separate = join(root, 'rebuild-library');
      await mkdir(separate);
      let l = await call('notebook_open', { path: separate, create: true, rebuild: false });
      l = await call('notebook_create', {
        root: separate,
        expected: l.revision,
        parent: '',
        kind: 'notebook',
        name: '数学',
        content: '',
      });
      const book = l.items[0];
      l = await call('notebook_create', {
        root: separate,
        expected: l.revision,
        parent: book.id,
        kind: 'chapter',
        name: '函数',
        content: '',
      });
      const chapter = l.items.find((i) => i.kind === 'chapter');
      await expect(
        call('notebook_create', {
          root: separate,
          expected: l.revision,
          parent: chapter.id,
          kind: 'chapter',
          name: '嵌套',
          content: '',
        }),
      ).rejects.toThrow('一层章节');
      await expect(
        call('notebook_create', {
          root: separate,
          expected: 'stale',
          parent: book.id,
          kind: 'note',
          name: '过时',
          content: '',
        }),
      ).rejects.toThrow('已变化');
      await writeFile(join(separate, '数学/函数/定义.md'), '# 函数定义');
      await writeFile(join(separate, '.inkdown/library.json'), '{broken');
      await expect(
        call('notebook_open', { path: separate, create: false, rebuild: false }),
      ).rejects.toThrow('元数据损坏');
      const rebuilt = await call('notebook_open', { path: separate, create: false, rebuild: true });
      expect(rebuilt.items.some((i) => i.name === '定义')).toBe(true);
      expect(await readFile(join(separate, '数学/函数/定义.md'), 'utf8')).toBe('# 函数定义');
    },
  );
  expect(errors).toEqual([]);
} catch (e) {
  console.error(e);
  process.exitCode = 1;
} finally {
  await writeFile(join(root, 'report.json'), JSON.stringify({ results, errors }, null, 2));
  await browser?.close();
  child?.kill();
  console.log(root);
}
