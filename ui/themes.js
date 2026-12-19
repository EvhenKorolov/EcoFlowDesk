// Палитры из Рапорт-Контроль; общие для окна и полоски на панели задач
const THEMES = [
  { id: 'ios', dark: 1, ru: 'iOS', bg: '#000000', text: '#ffffff', base: '28,28,30', ink: '235,235,245', top: '#000000', bottom: '#000000', blobs: ['rgba(0,0,0,0)', 'rgba(0,0,0,0)', 'rgba(0,0,0,0)'], accent: '#0a84ff', recv: '#bf5af2', done: '#30d158', late: '#ff453a', warn: '#ffd60a', p75: '#ff9f0a' },
  { id: 'dark', dark: 1, ru: 'Ночь', bg: '#0d1220', text: '#e6e9f2', base: '24,30,48', ink: '220,226,240', top: '#0e1424', bottom: '#0a0e1a', blobs: ['rgba(72,112,220,.26)', 'rgba(130,90,210,.22)', 'rgba(40,170,160,.10)'], accent: '#5b8def', recv: '#9a8ce0', done: '#3fb98a', late: '#e0697a', warn: '#d9a83c', p75: '#e2873a' },
  { id: 'graphite', dark: 1, ru: 'Графит', bg: '#121315', text: '#e8e8ea', base: '30,31,35', ink: '226,227,231', top: '#18191c', bottom: '#0e0f11', blobs: ['rgba(150,165,190,.14)', 'rgba(110,120,145,.14)', 'rgba(200,170,130,.06)'], accent: '#7aa2c8', recv: '#a49cc9', done: '#5fb592', late: '#df7480', warn: '#d4a84e', p75: '#d98a4e' },
  { id: 'oled', dark: 1, ru: 'Чёрная', bg: '#000000', text: '#ededed', base: '22,22,26', ink: '237,237,237', top: '#08080a', bottom: '#000000', blobs: ['rgba(10,132,255,.12)', 'rgba(60,60,80,.10)', 'rgba(255,255,255,.03)'], accent: '#0a84ff', recv: '#a597e6', done: '#4fc98e', late: '#ef7a86', warn: '#e0b04e', p75: '#ea9152' },
  { id: 'olive', dark: 1, ru: 'Хаки', bg: '#10130d', text: '#e7e9dc', base: '28,33,23', ink: '226,230,212', top: '#161b11', bottom: '#0b0d09', blobs: ['rgba(120,150,70,.24)', 'rgba(90,110,60,.24)', 'rgba(180,160,90,.10)'], accent: '#9bb661', recv: '#b3a3d6', done: '#74c08a', late: '#e07a6a', warn: '#d8ad4a', p75: '#dd8b45' },
  { id: 'ocean', dark: 1, ru: 'Океан', bg: '#07141a', text: '#e2eef0', base: '14,32,40', ink: '214,232,236', top: '#0a1b22', bottom: '#050d11', blobs: ['rgba(30,150,170,.26)', 'rgba(20,120,140,.22)', 'rgba(40,110,200,.14)'], accent: '#2bb3a8', recv: '#8f9ce6', done: '#63c787', late: '#ec7a7f', warn: '#e0b04f', p75: '#ea9150' },
  { id: 'emerald', dark: 1, ru: 'Изумруд', bg: '#07140f', text: '#e3f2ea', base: '16,36,28', ink: '220,240,230', top: '#0a1a13', bottom: '#050d09', blobs: ['rgba(30,180,120,.26)', 'rgba(20,130,90,.24)', 'rgba(40,140,200,.12)'], accent: '#34c38f', recv: '#a495e3', done: '#4fd08a', late: '#ef7b80', warn: '#e1b14c', p75: '#ec9152' },
  { id: 'amethyst', dark: 1, ru: 'Аметист', bg: '#110d1b', text: '#ebe6f6', base: '32,25,48', ink: '230,224,244', top: '#171226', bottom: '#0b0912', blobs: ['rgba(140,90,240,.28)', 'rgba(90,70,200,.26)', 'rgba(220,100,180,.12)'], accent: '#a78bfa', recv: '#d48be0', done: '#5fc79a', late: '#f07a92', warn: '#e2b04e', p75: '#ec8e5a' },
  { id: 'cosmos', dark: 1, ru: 'Космос', bg: '#0d0b19', text: '#eae9f2', base: '27,24,47', ink: '234,233,242', top: '#100e20', bottom: '#080710', blobs: ['rgba(143,156,255,.24)', 'rgba(68,52,178,.22)', 'rgba(186,71,209,.10)'], accent: '#8f9cff', recv: '#a597e6', done: '#4fc98e', late: '#ef7a86', warn: '#e0b04e', p75: '#ea9152' },
  { id: 'bordeaux', dark: 1, ru: 'Бордо', bg: '#170b10', text: '#f1e6e8', base: '40,20,27', ink: '240,224,228', top: '#1e0e15', bottom: '#0f080b', blobs: ['rgba(150,40,70,.30)', 'rgba(110,30,60,.28)', 'rgba(200,150,70,.10)'], accent: '#d0a85a', recv: '#c79ad8', done: '#6cc18f', late: '#ff7a8a', warn: '#e3b45a', p75: '#ec8f55' },
  { id: 'sunset', dark: 1, ru: 'Закат', bg: '#170c12', text: '#f5e9e6', base: '42,22,30', ink: '245,228,224', top: '#1f0f17', bottom: '#0f070b', blobs: ['rgba(240,110,70,.26)', 'rgba(170,50,110,.28)', 'rgba(250,180,90,.12)'], accent: '#ff8a5c', recv: '#cf9ae0', done: '#6cc995', late: '#ff6f86', warn: '#f0b44e', p75: '#ff9850' },
  { id: 'coffee', dark: 1, ru: 'Кофе', bg: '#14100c', text: '#f0e8df', base: '38,30,23', ink: '240,230,218', top: '#1b1510', bottom: '#0d0a07', blobs: ['rgba(190,130,70,.24)', 'rgba(140,80,50,.24)', 'rgba(230,190,130,.10)'], accent: '#d39b5f', recv: '#c09ad0', done: '#6fbf8a', late: '#e57a72', warn: '#dcae55', p75: '#e08f52' },
  { id: 'amber', dark: 1, ru: 'Янтарь', bg: '#19140b', text: '#f2eee9', base: '47,39,25', ink: '242,238,233', top: '#20190e', bottom: '#100d07', blobs: ['rgba(242,181,68,.22)', 'rgba(178,132,52,.22)', 'rgba(209,106,71,.10)'], accent: '#f2b544', recv: '#a597e6', done: '#4fc98e', late: '#ef7a86', warn: '#e0b04e', p75: '#ea9152' },
  { id: 'ios-light', dark: 0, ru: 'iOS', bg: '#f2f2f7', text: '#000000', base: '255,255,255', ink: '60,60,67', top: '#f2f2f7', bottom: '#f2f2f7', blobs: ['rgba(0,0,0,0)', 'rgba(0,0,0,0)', 'rgba(0,0,0,0)'], accent: '#007aff', recv: '#8944ab', done: '#248a3d', late: '#d70015', warn: '#b25000', p75: '#c93400' },
  { id: 'light', dark: 0, ru: 'День', bg: '#e9edf5', text: '#182033', base: '250,251,254', ink: '22,30,52', top: '#fafbfe', bottom: '#eef1f7', blobs: ['rgba(72,112,220,.20)', 'rgba(130,90,210,.16)', 'rgba(40,170,160,.10)'], accent: '#3f74df', recv: '#6f5fc6', done: '#1f9467', late: '#c9475b', warn: '#b07f12', p75: '#c4661c' },
  { id: 'cloud', dark: 0, ru: 'Облако', bg: '#eef0f3', text: '#1d232c', base: '252,252,253', ink: '29,35,44', top: '#f8f9fa', bottom: '#eaecef', blobs: ['rgba(120,140,170,.16)', 'rgba(150,160,180,.14)', 'rgba(200,180,150,.08)'], accent: '#4a6fa5', recv: '#6a5fa8', done: '#2b8a62', late: '#c24a57', warn: '#a87a14', p75: '#bb6a24' },
  { id: 'sand', dark: 0, ru: 'Пергамент', bg: '#f2ece0', text: '#2a2218', base: '253,250,244', ink: '42,34,24', top: '#faf6ee', bottom: '#efe7d8', blobs: ['rgba(214,160,90,.24)', 'rgba(200,120,80,.16)', 'rgba(170,190,120,.12)'], accent: '#a8742a', recv: '#7a5aa8', done: '#3f8a4f', late: '#b8453a', warn: '#a8780e', p75: '#b8621a' },
  { id: 'mint', dark: 0, ru: 'Мята', bg: '#e8f3ef', text: '#14302a', base: '248,253,251', ink: '20,48,42', top: '#f4fbf8', bottom: '#e3f0ea', blobs: ['rgba(60,180,150,.20)', 'rgba(120,200,170,.18)', 'rgba(90,170,220,.12)'], accent: '#1f8a70', recv: '#6a58b8', done: '#2f9d55', late: '#c4475a', warn: '#a87a10', p75: '#c0651c' },
  { id: 'lavender', dark: 0, ru: 'Лаванда', bg: '#eeebf8', text: '#241d3d', base: '251,250,255', ink: '36,29,61', top: '#f8f6fe', bottom: '#ebe7f8', blobs: ['rgba(140,110,230,.22)', 'rgba(110,130,230,.18)', 'rgba(230,140,200,.12)'], accent: '#6b5bd6', recv: '#b0479c', done: '#22906a', late: '#c9455e', warn: '#ab7c12', p75: '#c4641e' },
];
const rgb = hex => [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16)).join(',');
const themeById = id => THEMES.find(t => t.id === id) || THEMES[0];
function applyTheme(id, animate) {
  const t = themeById(id), b = document.body, s = b.style, d = t.dark;
  if (animate) { b.classList.add('fade'); clearTimeout(applyTheme.tm); applyTheme.tm = setTimeout(() => b.classList.remove('fade'), 450); }
  b.classList.toggle('light', !d);
  const shade = d ? '255,255,255' : t.ink;
  const set = {
    '--bg': t.bg, '--text': t.text, '--top': t.top, '--bottom': t.bottom,
    '--blob1': t.blobs[0], '--blob2': t.blobs[1], '--blob3': t.blobs[2],
    '--base-rgb': t.base, '--ink-rgb': t.ink,
    '--accent': t.accent, '--accent-rgb': rgb(t.accent), '--done': t.done, '--done-rgb': rgb(t.done),
    '--late': t.late, '--late-rgb': rgb(t.late), '--warn': t.warn, '--warn-rgb': rgb(t.warn), '--recv': t.recv, '--p75': t.p75,
    '--accent-ink': d ? `color-mix(in srgb, ${t.accent} 62%, white)` : t.accent,
    '--accent-fill': d ? `color-mix(in srgb, ${t.accent} 82%, black)` : t.accent,
    '--card': `rgba(${t.base},${d ? .9 : .94})`, '--sheet': d ? `rgb(${t.base})` : t.bg,
    '--fill': d ? 'rgba(255,255,255,.085)' : `rgba(${t.ink},.075)`, '--off': d ? 'rgba(255,255,255,.17)' : `rgba(${t.ink},.18)`, '--on': d ? t.done : '#34c759',
    '--thumb': d ? 'rgba(255,255,255,.2)' : '#ffffff', '--thumb-rim': d ? 'inset 0 1px 0 rgba(255,255,255,.14)' : '0 1px 3px rgba(0,0,0,.14)', '--on-tile': d ? '#000000' : '#ffffff',
    '--cap-hi': d ? 'rgba(255,255,255,.15)' : 'rgba(255,255,255,.95)', '--cap-lo': d ? 'rgba(255,255,255,.09)' : 'rgba(255,255,255,.75)',
    '--rim': d ? 'rgba(255,255,255,.22)' : '#ffffff', '--rim-lo': d ? 'rgba(255,255,255,.055)' : `rgba(${t.ink},.06)`,
    '--rim-2': d ? 'rgba(255,255,255,.13)' : `rgba(${t.ink},.14)`, '--glint': d ? 'rgba(255,255,255,.75)' : '#ffffff',
    '--surface': d ? 'rgba(0,0,0,.13)' : 'rgba(255,255,255,.4)',
    '--surface-hover': `rgba(${shade},${d ? .08 : .06})`,
    '--edge': `rgba(${shade},${d ? .12 : .13})`, '--edge-soft': `rgba(${shade},${d ? .07 : .08})`,
    '--well': `rgba(${shade},${d ? .06 : .07})`, '--field': d ? 'rgba(0,0,0,.22)' : 'rgba(255,255,255,.7)',
    '--shine': d ? 'rgba(255,255,255,.06)' : 'rgba(255,255,255,.9)', '--drop': d ? 'rgba(0,0,0,.6)' : `rgba(${t.ink},.18)`,
    '--muted': `rgba(${t.ink},${d ? .76 : .76})`, '--faint': `rgba(${t.ink},${d ? .56 : .58})`,
  };
  for (const k in set) s.setProperty(k, set[k]);
  if (window.applyOutColor) applyOutColor();   // цвет «выхода» на графиках, см. charts.js
}

