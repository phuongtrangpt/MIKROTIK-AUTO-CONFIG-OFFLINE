const fs = require('node:fs');
const path = require('node:path');
const root = path.resolve(__dirname, '..');
const output = path.join(root, 'desktop-dist');
const { version } = require('../src-tauri/tauri.conf.json');

fs.mkdirSync(output, { recursive: true });
fs.writeFileSync(path.join(output, 'desktop-version.js'), `globalThis.MTDesktopVersion = ${JSON.stringify(version)};\n`);
for (const file of ['style.css', 'core.js', 'app.js', 'desktop.js', 'discovery.js', 'lan-setup.js', 'setup-flow.js', 'wireguard.js', 'rollback.js']) {
  fs.copyFileSync(path.join(root, file), path.join(output, file));
}
fs.cpSync(path.join(root, 'assets'), path.join(output, 'assets'), { recursive: true });
let html = fs.readFileSync(path.join(root, 'index.html'), 'utf8');
html = html.replace('<script src="core.js"></script>', '<script src="desktop-version.js"></script>\n  <script src="core.js"></script>');
html = html.replace('<script src="update.js"></script>', '<script src="wireguard.js"></script>\n  <script src="rollback.js"></script>\n  <script src="discovery.js"></script>\n  <script src="lan-setup.js"></script>\n  <script src="setup-flow.js"></script>\n  <script src="desktop.js"></script>');
// Bản desktop khai và nạp ngay từng trang.
html = html.replace('QUY TRÌNH CẤU HÌNH', 'CẤU HÌNH VÀ NẠP TỪNG BƯỚC');
fs.writeFileSync(path.join(output, 'index.html'), html);
