// Run from the repository root on Windows with other Inkdown instances closed.
import { chromium, expect } from '@playwright/test';
import { spawn, execFileSync } from 'node:child_process';
import { mkdir, writeFile, readFile, mkdtemp } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { resolve, join } from 'node:path';
import { performance } from 'node:perf_hooks';
import { setTimeout as delay } from 'node:timers/promises';

const ps = (cmd) =>
  execFileSync('powershell.exe', ['-NoProfile', '-Command', cmd], {
    windowsHide: true,
    encoding: 'utf8',
  }).trim();
const base = resolve('artifacts/phase1');
await mkdir(base, { recursive: true });
const root = await mkdtemp(join(base, 'baseline-'));
const binary = resolve(
  process.env.INKDOWN_TEST_BINARY || 'src-tauri/target/release/Inkdown-fixed.exe',
);
const report = {
  sha256: createHash('sha256')
    .update(await readFile(binary))
    .digest('hex'),
  errors: [],
};
const doc = join(root, 'sample.md'),
  folder = join(root, 'notes');
await mkdir(folder);
for (let k = 0; k < 10000; k += 100)
  await Promise.all(
    Array.from({ length: 100 }, (_, i) =>
      writeFile(
        join(folder, k + i + '.md'),
        '# Note ' + (k + i) + '\n\n' + ((k + i) % 500 === 0 ? '目标词' : '样例内容'),
      ),
    ),
  );
for (const mb of [1, 10]) {
  const p = '中文阅读性能测试。'.repeat(40) + '\n\n',
    h = '# Benchmark\n\n',
    n = mb * 1024 ** 2 - Buffer.byteLength(h);
  await writeFile(
    mb === 1 ? doc : join(root, 'large.md'),
    h + p.repeat(Math.floor(n / Buffer.byteLength(p))) + 'a'.repeat(n % Buffer.byteLength(p)),
  );
}
const sample = (values) => {
  const v = [...values].sort((a, b) => a - b);
  return { median: v[Math.floor(v.length / 2)], p95: v[Math.ceil(v.length * 0.95) - 1], values };
};
if (
  ps(
    'Get-Process inkdown* -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Id; exit 0',
  )
)
  throw Error('Inkdown is already running');
const profile = join(root, 'profile');
const started = performance.now();
const child = spawn(binary, [], {
  windowsHide: true,
  stdio: 'ignore',
  env: {
    ...process.env,
    INKDOWN_DATA_DIR: join(root, 'data'),
    WEBVIEW2_USER_DATA_FOLDER: profile,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=0',
  },
});
let browser;
try {
  for (let i = 0; i < 200 && !browser; i++) {
    try {
      const port = parseInt(
        await readFile(join(profile, 'EBWebView', 'DevToolsActivePort'), 'utf8'),
      );
      browser = await chromium.connectOverCDP('http://127.0.0.1:' + port, { timeout: 1200 });
    } catch {
      await delay(60);
    }
  }
  if (!browser) throw Error('Isolated WebView unavailable');
  const page = browser.contexts()[0].pages()[0];
  page.on('pageerror', (e) => report.errors.push(String(e)));
  await page.locator('.prose h1').waitFor();
  if (!page.url().startsWith('http://tauri.localhost')) throw Error('Not a bundled test');
  report.launchWithCdpMs = performance.now() - started;
  report.webview = browser.version();
  report.viewport = await page.evaluate(() => [innerWidth, innerHeight, devicePixelRatio]);
  await page.keyboard.press('Control+w');
  await page.locator('.empty-main').waitFor();
  await delay(30000);
  report.privateBytes = JSON.parse(
    ps(
      '$p=Get-CimInstance Win32_Process; $ids=@(' +
        child.pid +
        '); do { $next=@($p|Where-Object {$_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids}|Select-Object -ExpandProperty ProcessId); $ids+=$next } while($next.Count); Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object {$_.IDProcess -in $ids} | Select-Object Name,WorkingSetPrivate | ConvertTo-Json',
    ),
  );
  console.log('idle', report.privateBytes);
  await page.evaluate(() => {
    window.picks = [];
    const f = window.fetch.bind(window);
    window.fetch = (url, o) =>
      decodeURIComponent(String(url)).includes('plugin:dialog|open')
        ? Promise.resolve(
            new Response(JSON.stringify(window.picks.shift()), {
              headers: { 'Content-Type': 'application/json', 'Tauri-Response': 'ok' },
            }),
          )
        : f(url, o);
  });
  const open = async (path) => {
    await page.evaluate((p) => window.picks.push([p]), path);
    const start = performance.now();
    await page.keyboard.press('Control+o');
    await page.waitForFunction(
      () =>
        document.querySelector('.prose h1')?.textContent.includes('Benchmark') &&
        !document.querySelector('.render-progress'),
    );
    return performance.now() - start;
  };
  const times = [];
  for (let n = 0; n < 5; n++) {
    times.push(await open(doc));
    if (n < 4) {
      await page.keyboard.press('Control+w');
      await page.locator('.empty-main').waitFor();
    }
  }
  report.open1MiBMs = sample(times);
  console.log('open', times);
  await page.keyboard.press('Control+w');
  await page.locator('.empty-main').waitFor();
  const ordinary = join(root, 'scroll.md');
  await writeFile(ordinary, '# Benchmark\n\n' + '## 段落\n\n阅读与滚动测试。\n\n'.repeat(100));
  await open(ordinary);
  report.scroll = await page.evaluate(async () => {
    const el = document.querySelector('.preview-scroll'),
      d = [];
    let prev = await new Promise(requestAnimationFrame);
    for (let n = 0; n < 180; n++) {
      el.scrollTop += 8;
      const now = await new Promise(requestAnimationFrame);
      d.push(now - prev);
      prev = now;
    }
    return {
      fps: (d.length * 1000) / d.reduce((a, b) => a + b),
      maxMs: Math.max(...d),
      over25Ms: d.filter((x) => x > 25).length,
      px: el.scrollTop,
    };
  });
  await page.keyboard.press('Control+w');
  await page.locator('.empty-main').waitFor();
  await open(join(root, 'large.md'));
  await page.getByRole('button', { name: '分栏', exact: true }).click();
  await page.locator('.cm-content').press('Control+End');
  await delay(900);
  report.previewMode = await page.locator('.large-document-bar span').first().innerText();
  await page.evaluate(() => {
    window.latencies = [];
    document.querySelector('.cm-content').addEventListener('beforeinput', () => {
      const t = performance.now();
      requestAnimationFrame(() => window.latencies.push(performance.now() - t));
    });
  });
  for (const mode of ['manual', 'live']) {
    if (mode === 'live') {
      await page.getByRole('button', { name: '启用实时预览' }).click();
      await expect(page.locator('.large-document-bar span').first()).toContainText('实时预览');
      await page.locator('.cm-content').press('Control+End');
      await delay(3000);
    }
    await page.evaluate(() => {
      window.latencies = [];
    });
    for (let n = 0; n < 50; n++) {
      await page.keyboard.type('a');
      await delay(125);
    }
    await page.waitForFunction(() => window.latencies.length >= 50);
    const result = sample(await page.evaluate(() => window.latencies));
    expect(result.values).toHaveLength(50);
    report[mode + 'Input10MiBMs'] = result;
    console.log(mode, result.p95);
  }
  await page.keyboard.press('Control+w');
  await page.getByRole('button', { name: '放弃修改', exact: true }).click();
  await page.locator('.empty-main').waitFor();
  await delay(1200);
  const invoke = (command, args) =>
    page.evaluate(({ command, args }) => window.__TAURI_INTERNALS__.invoke(command, args), {
      command,
      args,
    });
  const path = await invoke('open_workspace', { path: folder });
  const t0 = performance.now();
  await invoke('index_workspace', { path });
  report.indexMs = performance.now() - t0;
  for (const [query, count] of [
    ['目标词', 20],
    ['无此单词', 0],
  ]) {
    const durations = [];
    for (let n = 0; n < 5; n++) {
      const t = performance.now(),
        result = await invoke('search_workspace', { path, query, sensitive: false, overlays: [] });
      durations.push(performance.now() - t);
      expect(result.hits).toHaveLength(count);
      expect(result.cancelled).toBe(false);
    }
    report[count ? 'hitMs' : 'missMs'] = sample(durations);
    console.log(query, durations);
  }
  expect(report.errors).toEqual([]);
} catch (e) {
  report.failure = String(e);
  throw e;
} finally {
  await writeFile(join(root, 'report.json'), JSON.stringify(report, null, 2));
  console.log(root);
  await browser?.close();
  if (child.exitCode === null) child.kill();
}
