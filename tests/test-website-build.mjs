import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';

const builder = resolve('scripts/build-website.mjs');
const sha = (value) => createHash('sha256').update(value).digest('hex');
function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'inkdown-site-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const dir of ['website', 'native/verification', 'rc', 'stable'])
    mkdirSync(join(root, dir), { recursive: true });
  const put = (path, data) => writeFileSync(join(root, path), data);
  const read = (path) => readFileSync(join(root, path), 'utf8');
  put('website/index.html', '{{native}} + {{stable}}');
  for (const id of ['books', 'split', 'books-dark', 'pdf'])
    put('native/verification/' + id + '.png', id);
  const prefix = 'Inkdown-Native-1.0.0-rc.1-x64';
  const rcFile = prefix + '-SHA256SUMS.txt';
  const rcNames = [prefix + '-portable.zip', prefix + '-setup.exe', 'verify-native-windows.ps1'];
  const internal = [
    '.inkdown-native',
    'inkdown-native.exe',
    'inkdown-typeset.exe',
    'LICENSE',
    'README.md',
    'THIRD_PARTY_NOTICES.txt',
  ].map((name) => prefix + '/' + name);
  const oldNames = [
    'Inkdown_0.5.0_x64-setup.exe',
    'Inkdown_0.5.0_x64-standalone.zip',
    'Inkdown.exe',
    'LICENSE',
    'THIRD_PARTY_NOTICES.txt',
  ];
  const sums = (files) => files.map((name) => sha(name) + '  ' + name + '\n').join('');
  for (const name of rcNames) put('rc/' + name, name);
  for (const name of oldNames) put('stable/' + name, name);
  const manifest = sums([...rcNames, ...internal]);
  put('native/verification/SHA256SUMS.txt', manifest);
  put('rc/' + rcFile, manifest);
  put('stable/SHA256SUMS.txt', sums(oldNames));
  const meta = (tagName, isPrerelease) => ({
    tagName,
    isDraft: false,
    isPrerelease,
    publishedAt: '2026-12-26T17:24:54Z',
  });
  const native = meta('v1.0.0-rc.1', true),
    stable = meta('v0.5.0', false);
  put('native.json', JSON.stringify(native));
  put('stable.json', JSON.stringify(stable));
  const run = () =>
    spawnSync(process.execPath, [builder, 'rc', 'native.json', 'stable', 'stable.json', 'site'], {
      cwd: root,
      encoding: 'utf8',
    });
  const rejected = (reason) => {
    const result = run();
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, reason);
    assert.equal(existsSync(join(root, 'site')), false);
  };
  return { run, rejected, put, read, native, stable, rcFile, prefix, manifest };
}
test('builds two separate download trees without publishing paths inside the ZIP', (t) => {
  const { run, read, prefix } = fixture(t);
  const result = run();
  assert.equal(result.status, 0, result.stderr);
  assert.equal(read('site/index.html'), 'v1.0.0-rc.1 + v0.5.0');
  const info = JSON.parse(read('site/release.json'));
  assert.equal(info.isPrerelease, true);
  assert.equal(info.stable.isPrerelease, false);
  const files = JSON.parse(read('site/manifest.json'));
  assert.equal(Object.keys(files).filter((p) => p.startsWith('downloads/')).length, 10);
  assert.equal(
    files['downloads/v1.0.0-rc.1/' + prefix + '-setup.exe'],
    info.assets.installer.sha256,
  );
  assert.equal(files['downloads/v0.5.0/Inkdown.exe'], info.stable.assets.binary.sha256);
  assert.notEqual(run().status, 0, 'must refuse to overwrite an existing directory');
});
test('rejects drafts, unapproved version formats and swapped channels', (t) => {
  const { native, stable, put, rejected } = fixture(t);
  for (const invalid of [
    { isDraft: true },
    { isPrerelease: false },
    { tagName: 'v1.0.0-rc.1/../test' },
    { tagName: 'v1.0.0-beta.1' },
  ]) {
    put('native.json', JSON.stringify({ ...native, ...invalid }));
    rejected(/Unexpected release/);
  }
  put('native.json', JSON.stringify(native));
  put('stable.json', JSON.stringify({ ...stable, isPrerelease: true }));
  rejected(/Unexpected release/);
});
test('checks both binaries and rejects a substituted native checksum manifest', (t) => {
  const { put, rcFile, prefix, manifest, rejected } = fixture(t);
  const name = prefix + '-setup.exe';
  put('rc/' + name, 'corrupt');
  rejected(/Checksum mismatch/);
  put('rc/' + rcFile, manifest.replace(sha(name), sha('corrupt')));
  rejected(/do not match the verified release/);
  put('rc/' + rcFile, manifest);
  put('rc/' + name, name);
  put('stable/Inkdown.exe', 'corrupt');
  rejected(/Checksum mismatch/);
});
test('rejects duplicate entries and unknown paths even in a local fixture', (t) => {
  const { put, manifest, rcFile, rejected } = fixture(t);
  for (const extra of ['../outside', 'other/file', 'verify-native-windows.ps1']) {
    const altered = manifest + sha(extra) + '  ' + extra + '\n';
    put('rc/' + rcFile, altered);
    put('native/verification/SHA256SUMS.txt', altered);
    rejected(/Invalid or duplicate checksum/);
  }
});
