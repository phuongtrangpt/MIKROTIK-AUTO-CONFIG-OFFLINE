'use strict';
const assert = require('node:assert/strict');
const {execFileSync} = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const root = path.resolve(__dirname, '..');
const read = file => fs.readFileSync(path.join(root, file), 'utf8');
const css = read('style.css');
const fonts = [...css.matchAll(/url\("([^"]+)"\)/g)].map(match => match[1]);

test('phông đóng gói cục bộ, không tham chiếu Internet', () => {
  assert.doesNotMatch(css, /https?:|url\(\s*["']?\/\/|@import/);
  for (const family of ['Chakra Petch', 'Be Vietnam Pro', 'JetBrains Mono'])
    for (const range of ['U+20-7E', 'U+1EA0-1EF9'])
      assert.ok(css.split('\n').some(line => line.startsWith('@font-face') && line.includes(`"${family}"`) && line.includes(range)), family + ' ' + range);
  assert.equal(fonts.length, 14);
  for (const file of fonts) assert.equal(fs.readFileSync(path.join(root, file)).toString('latin1', 0, 4), 'wOF2', file);
});

test('phông có mặt trong bản desktop, ZIP web và danh sách cập nhật', () => {
  execFileSync(process.execPath, [path.join(root, 'scripts/prepare-desktop.cjs')]);
  const updater = read('CAP_NHAT_TU_DONG.ps1');
  for (const name of fs.readdirSync(path.join(root, 'assets/fonts'))) {
    const file = 'assets/fonts/' + name;
    assert.ok(fs.existsSync(path.join(root, 'desktop-dist', file)), file);
    assert.ok(updater.includes(`'${file}'`), file);
  }
  assert.match(read('.github/workflows/publish-release.yml'), /cp -r assets tests dist\//);
});

test('nền tối của bản web khớp với bản desktop', () => {
  const block = start => css.slice(css.indexOf(start) + start.length).split('}')[0];
  assert.equal(block(':root:not([data-theme]){'), block(':root[data-theme="dark"]{'));
});
