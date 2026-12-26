import { chromium, expect } from '@playwright/test';
import { createServer } from 'node:http';
import { readFile, mkdir } from 'node:fs/promises';
import { resolve, join, extname, sep } from 'node:path';
import { createHash } from 'node:crypto';
// A browser may automatically upgrade the public HTTP mirror to HTTPS.
// Keep local UI assertions separate from byte-for-byte public verification.
// Never disable HTTPS upgrades or certificate validation in the browser.
const site = process.argv[2] || 'artifacts/site';
const live = /^https?:\/\//.test(site);
const root = live ? null : resolve(site);
const published = process.argv[3];
if (live && published) throw Error('Expected a local build directory before the public URL');
const mime = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css',
  '.js': 'text/javascript',
  '.json': 'application/json',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
};
const server = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, 'http://localhost');
    if (!url.pathname.startsWith('/inkdown/')) throw Error('Outside base');
    const path = resolve(
      root,
      decodeURIComponent(url.pathname.slice('/inkdown/'.length)) || 'index.html',
    );
    if (path !== root && !path.startsWith(root + sep)) throw Error('Outside root');
    const bytes = await readFile(path);
    res.writeHead(200, { 'Content-Type': mime[extname(path)] || 'application/octet-stream' });
    res.end(bytes);
  } catch {
    res.writeHead(404);
    res.end('Not found');
  }
});
if (!live) await new Promise((r) => server.listen(0, '127.0.0.1', r));
const base = live ? new URL('./', site).href : `http://127.0.0.1:${server.address().port}/inkdown/`;
const browser = await chromium.launch({ channel: 'chrome', headless: true });
const errors = [];
try {
  const page = await browser.newPage();
  page.on('pageerror', (e) => errors.push(e.message));
  const output = live ? 'artifacts/website-live' : 'artifacts/website-preview';
  await mkdir(output, { recursive: true });
  const response = await fetch(base + 'release.json', { cache: 'no-cache' });
  if (!response.ok) throw Error('Release unavailable');
  const release = await response.json();
  const repo = 'https://github.com/machaoxin0407/inkdown/releases/tag/';
  if (
    !release.isPrerelease ||
    release.stable.isPrerelease ||
    !/^v\d+\.\d+\.\d+-rc\.\d+$/.test(release.version)
  )
    throw Error('Unexpected download channels');
  for (const width of [1440, 768, 375, 320]) {
    await page.setViewportSize({ width, height: 1000 });
    await page.goto(base);
    await expect(page.locator('#version')).toHaveText(release.version);
    await expect(page.locator('#stable h3')).toContainText(release.stable.version);
    await expect(page.locator('#installer')).toHaveAttribute(
      'download',
      release.assets.installer.name,
    );
    await expect(page.locator('#portable-size')).toHaveText(
      (release.assets.portable.size / 1e6).toFixed(2) + ' MB',
    );
    for (const img of await page.locator('img').all())
      if (!(await img.evaluate((el) => el.complete && el.naturalWidth > 0)))
        throw Error('Broken screenshot');
    if (!(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)))
      throw Error('Horizontal overflow ' + width);
    await page.screenshot({ path: output + '/width-' + width + '.png', fullPage: true });
    await page.locator('.hero .button').click();
    await expect(page.locator('#installer')).toBeInViewport();
  }
  for (const button of await page.locator('.window-bar button').all()) {
    const id = await button.getAttribute('data-view');
    await button.click();
    await expect(button).toHaveAttribute('aria-pressed', 'true');
    await expect(page.locator('.window-bar [aria-pressed=true]')).toHaveCount(1);
    await expect(page.locator('#preview')).toHaveAttribute('src', './assets/native-' + id + '.png');
    await page.locator('#preview').evaluate((el) => el.decode());
  }
  for (const link of await page.locator('a[href^="#"]').all()) {
    if (!(await page.locator(await link.getAttribute('href')).count()))
      throw Error('Broken anchor');
  }
  const pinned = (await readFile('native/verification/SHA256SUMS.txt', 'utf8')).trim();
  for (const [info, prefix] of [
    [release, ''],
    [release.stable, 'stable-'],
  ]) {
    await expect(page.locator(prefix ? '#stable-link' : '#backup')).toHaveAttribute(
      'href',
      repo + info.version,
    );
    for (const type of ['installer', 'portable', 'checksums']) {
      const asset = info.assets[type];
      const href = await page.locator('#' + prefix + type).getAttribute('href');
      if (href !== './downloads/' + info.version + '/' + asset.name)
        throw Error('Wrong channel for ' + type);
      const download = await fetch(new URL(href, base));
      if (!download.ok) throw Error('Broken download ' + href);
      const bytes = Buffer.from(await download.arrayBuffer());
      const digest = createHash('sha256').update(bytes).digest('hex');
      if (bytes.length !== asset.size || digest !== asset.sha256)
        throw Error('Download mismatch ' + href);
      if (
        !prefix &&
        (type === 'checksums'
          ? bytes.toString().trim() !== pinned
          : !pinned.includes(digest + '  ' + asset.name))
      )
        throw Error('Download differs from reviewed package');
      console.log('Verified', asset.name, bytes.length, digest);
    }
  }
  async function checkFallback() {
    await page.reload();
    await expect(page.locator('#release-status')).toContainText('GitHub 备用下载');
    for (const [info, prefix] of [
      [release, ''],
      [release.stable, 'stable-'],
    ])
      for (const name of ['installer', 'portable', 'checksums']) {
        const link = page.locator('#' + prefix + name);
        await expect(link).toHaveAttribute('href', repo + info.version);
        await expect(link).not.toHaveAttribute('download', /.+/);
      }
  }
  await page.route('**/release.json', (route) => route.abort());
  await checkFallback();
  await page.unroute('**/release.json');
  const invalid = structuredClone(release);
  invalid.stable.assets.checksums.name = '../other-file';
  await page.route('**/release.json', (route) => route.fulfill({ json: invalid }));
  await checkFallback();
  const noScript = await browser.newPage({ javaScriptEnabled: false });
  await noScript.goto(base);
  await expect(noScript.locator('#installer')).toHaveAttribute('href', repo + release.version);
  await expect(noScript.locator('#stable-portable')).toHaveAttribute(
    'href',
    repo + release.stable.version,
  );
  await expect(noScript.locator('.window-bar')).toBeHidden();
  await noScript.keyboard.press('Tab');
  await expect(noScript.locator('.skip')).toBeFocused();
  if (errors.length) throw Error(errors.join('\n'));
  console.log(
    'PASS responsive layouts, gallery, keyboard, native and stable downloads, offline metadata and no-script fallbacks',
  );
} finally {
  await browser.close();
  if (!live) server.close();
}

// Only use file names and digests from the locally verified build. Remote
// responses are hashed as byte streams, never executed or saved to disk.
if (published) {
  const mirror = new URL(published);
  if (!['http:', 'https:'].includes(mirror.protocol) || !mirror.pathname.endsWith('/'))
    throw Error('Expected a public HTTP(S) base URL ending in /');
  const manifest = JSON.parse(await readFile(join(root, 'manifest.json'), 'utf8'));
  const options = { cache: 'no-cache', redirect: 'error' };
  const response = await fetch(new URL('manifest.json', mirror), options);
  if (!response.ok) throw Error('Public manifest unavailable');
  const online = await response.json();
  if (
    Object.keys(online).length !== Object.keys(manifest).length ||
    Object.entries(manifest).some(([key, digest]) => online[key] !== digest)
  )
    throw Error('Public manifest differs from local build');
  for (const [path, expected] of Object.entries(manifest)) {
    const url = new URL(path, mirror);
    if (url.origin !== mirror.origin || !url.pathname.startsWith(mirror.pathname))
      throw Error('Invalid local manifest path');
    const file = await fetch(url, options);
    if (!file.ok) throw Error('Public resource unavailable: ' + path);
    const hash = createHash('sha256');
    for await (const chunk of file.body) hash.update(chunk);
    if (hash.digest('hex') !== expected) throw Error('Public hash mismatch: ' + path);
    console.log('Public SHA-256 verified', path);
  }
  console.log('PASS public manifest and all', Object.keys(manifest).length, 'files');
}
