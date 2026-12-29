// Chạy app.js và desktop.js với DOM giả và Rust giả; dùng chung cho các bài thử luồng desktop.
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const read = name => fs.readFileSync(path.join(__dirname, '..', '..', name), 'utf8');
const settle = async () => { for (let i = 0; i < 80; i++) await new Promise(resolve => setImmediate(resolve)); };

function launch(handlers = {}) {
  const byId = new Map();
  const element = () => {
    const listeners = {};
    const item = {
      children: [], dataset: {}, style: {}, value: '', textContent: '', innerHTML: '', hidden: false, checked: false, disabled: false, open: false,
      classList: {add() {}, remove() {}},
      set id(value) { byId.set(value, item); },
      append(...nodes) { item.children.push(...nodes); },
      replaceChildren(...nodes) { item.children = nodes; },
      before() {}, focus() {}, click() {}, appendChild() {}, reset() {}, setAttribute() {}, removeAttribute() {}, remove() {},
      addEventListener(type, handler) { (listeners[type] ||= []).push(handler); },
      fire(type, target) { (listeners[type] || []).forEach(handler => handler({target})); },
      querySelector: () => element(), querySelectorAll: () => [],
      showModal() { item.open = true; },
      close() { item.open = false; item.fire('close'); }
    };
    return item;
  };
  const get = id => {
    if (!byId.has(id)) byId.set(id, element());
    return byId.get(id);
  };
  const app = {get, calls: [], asked: [], stored: new Map([['studio-setup-v1', JSON.stringify([{project: 'A', gateway: '192.168.88.1/24', username: 'admin', caPem: 'CA'}])]]),
    answer: true, created: [], copied: [], clock: 0, scans: new Map()};
  let timers = 0;
  const cancelled = new Set();
  const window = {
    __TAURI__: {core: {invoke: async (command, args) => {
      app.calls.push({command, args});
      return handlers[command] ? handlers[command](args) : command === 'discover_routers' ? {warnings: [], adapters: [], routers: []} : undefined;
    }, Channel: class {}}}
  };
  Object.assign(window, {
    window, console, crypto: globalThis.crypto, navigator: {clipboard: {writeText: async text => { app.copied.push(text); }}}, scrollTo() {},
    document: {getElementById: get, querySelector: () => element(), body: element(), documentElement: element(),
      createElement: () => { const item = element(); app.created.push(item); return item; }},
    localStorage: {getItem: key => app.stored.get(key) ?? null, setItem: (key, value) => app.stored.set(key, value)},
    matchMedia: () => ({matches: false}),
    confirm: text => { app.asked.push(text); return app.answer; },
    // Mọi khoảng chờ trôi qua ngay, trừ lượt dò định kỳ: test tự gọi `rescan()`.
    setTimeout: run => {
      const id = ++timers;
      if (run.name === 'scan') app.scans.set(id, run);
      else setImmediate(() => { if (!cancelled.has(id)) run(); });
      return id;
    },
    clearTimeout: id => { app.scans.delete(id); cancelled.add(id); }
  });
  const context = vm.createContext(window);
  window.testNow = () => Date.now() + app.clock;
  vm.runInContext('Date.now = () => testNow()', context);
  for (const file of ['core.js', 'discovery.js', 'lan-setup.js', 'setup-flow.js', 'desktop.js', 'app.js']) vm.runInContext(read(file), context);
  const content = get('stepContent');
  Object.assign(app, {
    window,
    dialogOpen: () => app.created.some(item => item.open),
    close: () => app.created.find(item => item.open).close(),
    phase: () => ['studioPhase1', 'studioPhase2', 'studioFound'].findIndex(id => !get(id).hidden) + 1,
    button: text => app.created.find(item => item.textContent === text && !item.hidden),
    async rescan(later = 0) {
      app.clock += later;
      const due = [...app.scans.values()];
      app.scans.clear();
      due.forEach(run => run());
      await settle();
    },
    async submit(id) { get(id).onsubmit({preventDefault() {}}); await settle(); },
    async load(data) {
      const text = JSON.stringify({app: 'MikroTik Auto Config Studio', schema: 1, data});
      get('importJsonFile').fire('change', {id: 'importJsonFile', files: [{size: text.length, text: async () => text}], dataset: {}});
      await settle();
    },
    html: () => content.innerHTML,
    title: () => get('pageTitle').textContent,
    next: () => get('nextStep').fire('click'),
    skip: () => get('skipStep').fire('click'),
    set: (path, value) => content.fire('change', {dataset: {path}, value, checked: value, type: typeof value === 'boolean' ? 'checkbox' : 'select-one', tagName: 'SELECT'}),
    pick: (id, value) => content.fire('change', {id, value, dataset: {}}),
    main: () => get('stageMain').onclick(),
    note: () => get('stageNote').textContent
  });
  return app;
}

module.exports = {launch, settle};
