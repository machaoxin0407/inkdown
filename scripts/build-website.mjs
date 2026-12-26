import { cp, mkdir, readFile, writeFile, readdir, lstat } from 'node:fs/promises';
import { resolve, join } from 'node:path';
import { createHash } from 'node:crypto';

const [nativeDir, nativeMeta, stableDir, stableMeta, outArg = 'artifacts/site'] =
  process.argv.slice(2);
if (!nativeDir || !nativeMeta || !stableDir || !stableMeta)
  throw Error(
    'Usage: node scripts/build-website.mjs NATIVE_DIR NATIVE_JSON STABLE_DIR STABLE_JSON [OUTPUT]',
  );
const out = resolve(outArg);
const hash = (bytes) => createHash('sha256').update(bytes).digest('hex');
const text = async (path) => (await readFile(path, 'utf8')).replace(/^\uFEFF/, '');

async function validate(folder, metadata, native) {
  const release = JSON.parse(await text(metadata));
  const version = release.tagName;
  const tag = native ? /^v\d+\.\d+\.\d+-rc\.[1-9]\d*$/ : /^v\d+\.\d+\.\d+$/;
  if (
    typeof version !== 'string' ||
    !tag.test(version) ||
    release.isDraft !== false ||
    release.isPrerelease !== native ||
    !release.publishedAt
  )
    throw Error('Unexpected release channel or unpublished release');

  const prefix = `Inkdown-Native-${version.slice(1)}-x64`;
  const names = native
    ? {
        installer: `${prefix}-setup.exe`,
        portable: `${prefix}-portable.zip`,
        verification: 'verify-native-windows.ps1',
        checksums: `${prefix}-SHA256SUMS.txt`,
      }
    : {
        installer: `Inkdown_${version.slice(1)}_x64-setup.exe`,
        portable: `Inkdown_${version.slice(1)}_x64-standalone.zip`,
        binary: 'Inkdown.exe',
        license: 'LICENSE',
        notices: 'THIRD_PARTY_NOTICES.txt',
        checksums: 'SHA256SUMS.txt',
      };

  const sumsFile = join(folder, names.checksums);
  const sumsText = (await text(sumsFile)).replace(/\r\n/g, '\n');
  // The native manifest also lists the six files *inside* the ZIP. They are
  // never paths to copy off disk. Pin the published list to the reviewed build.
  if (
    native &&
    sumsText !== (await text('native/verification/SHA256SUMS.txt')).replace(/\r\n/g, '\n')
  )
    throw Error('Native checksums do not match the verified release');
  const expected = new Set(Object.values(names).filter((n) => n !== names.checksums));
  if (native) {
    for (const item of [
      '.inkdown-native',
      'inkdown-native.exe',
      'inkdown-typeset.exe',
      'LICENSE',
      'README.md',
      'THIRD_PARTY_NOTICES.txt',
    ])
      expected.add(`${prefix}/${item}`);
  }
  const sums = new Map();
  for (const line of sumsText.trimEnd().split('\n')) {
    const match = /^([a-fA-F0-9]{64})  (.+)$/.exec(line);
    if (!match || !expected.delete(match[2])) throw Error('Invalid or duplicate checksum entry');
    sums.set(match[2], match[1].toLowerCase());
  }
  if (expected.size) throw Error('Missing checksum entry');

  const data = {
    version,
    date: new Date(release.publishedAt).toISOString().slice(0, 10),
    isPrerelease: release.isPrerelease,
    assets: {},
  };
  for (const [key, name] of Object.entries(names)) {
    const path = join(folder, name);
    if (!(await lstat(path)).isFile()) throw Error('Expected a regular file');
    const bytes = await readFile(path);
    const sha256 = hash(bytes);
    if (key !== 'checksums' && sums.get(name) !== sha256) throw Error(`Checksum mismatch: ${name}`);
    data.assets[key] = { name, size: bytes.length, sha256 };
  }
  return data;
}

// Validate both complete sets before creating the deployment directory.
const native = await validate(nativeDir, nativeMeta, true);
const stable = await validate(stableDir, stableMeta, false);
const html = (await text('website/index.html'))
  .replaceAll('{{native}}', native.version)
  .replaceAll('{{stable}}', stable.version);
if (html.includes('{{')) throw Error('Unresolved site template');
await mkdir(resolve(out, '..'), { recursive: true });
await mkdir(out);
await cp('website', out, { recursive: true });
await writeFile(join(out, 'index.html'), html);
for (const id of ['books', 'split', 'books-dark', 'pdf']) {
  await cp(`native/verification/${id}.png`, join(out, 'assets', `native-${id}.png`));
}
for (const [folder, data] of [
  [nativeDir, native],
  [stableDir, stable],
]) {
  const downloads = join(out, 'downloads', data.version);
  await mkdir(downloads, { recursive: true });
  for (const { name } of Object.values(data.assets))
    await cp(join(folder, name), join(downloads, name));
}
await writeFile(join(out, 'release.json'), JSON.stringify({ ...native, stable }, null, 2) + '\n');

const manifest = {};
async function walk(dir, prefix = '') {
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const relative = prefix + entry.name;
    if (entry.isDirectory()) await walk(join(dir, entry.name), relative + '/');
    else if (entry.isFile()) manifest[relative] = hash(await readFile(join(dir, entry.name)));
    else throw Error('Unexpected non-file');
  }
}
await walk(out);
for (const release of [native, stable]) {
  for (const asset of Object.values(release.assets)) {
    if (manifest[`downloads/${release.version}/${asset.name}`] !== asset.sha256)
      throw Error('A file changed while preparing the site');
  }
}
await writeFile(join(out, 'manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
console.log(
  `Prepared ${native.version} and ${stable.version}: ${Object.keys(manifest).length} verified files`,
);
