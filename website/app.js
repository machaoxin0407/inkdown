const byId = (id) => document.getElementById(id);
const tagUrl = 'https://github.com/machaoxin0407/inkdown/releases/tag/';

// Keep all six GitHub fallback links intact until both channels validate.
function downloads(release, native) {
  const prefix = native ? '' : 'stable-';
  const tag = native ? /^v\d+\.\d+\.\d+-rc\.[1-9]\d*$/ : /^v\d+\.\d+\.\d+$/;
  const version = release.version;
  if (
    !tag.test(version) ||
    release.isPrerelease !== native ||
    byId(native ? 'release-link' : 'stable-link').href !== tagUrl + version ||
    !/^\d{4}-\d{2}-\d{2}$/.test(release.date)
  )
    throw Error('Invalid channel');

  const name = native
    ? 'Inkdown-Native-' + version.slice(1) + '-x64'
    : 'Inkdown_' + version.slice(1) + '_x64';
  const expected = {
    installer: name + '-setup.exe',
    portable: name + (native ? '-portable.zip' : '-standalone.zip'),
    checksums: native ? name + '-SHA256SUMS.txt' : 'SHA256SUMS.txt',
  };
  return Object.entries(expected).map(([key, filename]) => {
    const asset = release.assets[key];
    if (
      asset.name !== filename ||
      !Number.isSafeInteger(asset.size) ||
      asset.size < 1 ||
      !/^[a-f0-9]{64}$/.test(asset.sha256)
    )
      throw Error('Invalid download');
    return { id: prefix + key, href: './downloads/' + version + '/' + filename, asset };
  });
}

async function showRelease() {
  const status = byId('release-status');
  try {
    const response = await fetch('./release.json', {
      cache: 'no-cache',
      signal: AbortSignal.timeout(8000),
    });
    if (!response.ok) throw Error('Release unavailable');
    const release = await response.json();
    const links = [...downloads(release, true), ...downloads(release.stable, false)];
    for (const { id, href, asset } of links) {
      const link = byId(id);
      link.href = href;
      link.download = asset.name;
      const size = byId(id + '-size');
      if (size) size.textContent = (asset.size / 1e6).toFixed(2) + ' MB';
    }
    status.textContent = release.date + ' 发布 · ' + release.version;
  } catch {
    status.textContent = '暂时无法读取站内下载信息，请使用 GitHub 备用下载。';
  }
}
showRelease();

const views = {
  books: '笔记本、章节和标签，随手找到上次读到的内容。',
  split: '左边写 Markdown，右边同步预览排版。',
  'books-dark': '深色模式下，正文和图表一起切换配色。',
  pdf: '导出前预览纸张、方向、边距和页码。',
};
const controls = document.querySelector('.window-bar');
const preview = byId('preview');
controls.hidden = false;
for (const button of controls.querySelectorAll('button')) {
  button.addEventListener('click', () => {
    const key = button.dataset.view;
    preview.src = './assets/native-' + key + '.png';
    preview.alt = button.textContent + ' · ' + views[key];
    byId('caption').textContent = views[key];
    for (const item of controls.querySelectorAll('button'))
      item.setAttribute('aria-pressed', String(item === button));
  });
}
