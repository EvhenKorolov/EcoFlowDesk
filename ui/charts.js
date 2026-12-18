// Графики и диаграммы EcoFlow Desk. История — точки раз в 30 с за сутки:
// { t, in, out, soc, vin, sun, ac, usb, car, tb, ti }.
const STEP = 30;
const GAP = STEP * 4;            // разрыв больше — станция не была на связи / программа не работала
const cssv = n => getComputedStyle(document.body).getPropertyValue(n).trim();
const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const hm = s => new Date(s * 1000).toLocaleTimeString('ru-RU', { hour: '2-digit', minute: '2-digit' });
const nfc = (v, d = 0) => v == null || isNaN(v) ? '—' : Number(v).toLocaleString('ru-RU', { minimumFractionDigits: d, maximumFractionDigits: d });
function dur(sec) {
  const m = Math.round(sec / 60), h = Math.floor(m / 60);
  return h ? `${h} ч ${m % 60} мин` : `${m} мин`;
}

/* Цвет «выхода»: акцент темы, а если он почти совпадает с зелёным «входа» — фиолетовый */
function hue(hex) {
  const [r, g, b] = [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16) / 255);
  const mx = Math.max(r, g, b), mn = Math.min(r, g, b), d = mx - mn;
  if (!d) return 0;
  const h = mx === r ? ((g - b) / d) % 6 : mx === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return (h * 60 + 360) % 360;
}
function outColor() {
  const a = cssv('--accent'), d = cssv('--done');
  if (!a.startsWith('#') || !d.startsWith('#')) return a || '#5b8def';
  const diff = Math.abs(hue(a) - hue(d)), dist = Math.min(diff, 360 - diff);
  return dist < 40 ? cssv('--recv') : a;
}
function applyOutColor() { document.body.style.setProperty('--out', outColor()); }

function niceMax(v) { const p = Math.pow(10, Math.floor(Math.log10(Math.max(v, 1e-6)))); for (const m of [1, 1.5, 2, 3, 4, 5, 6, 8, 10]) if (m * p >= v) return m * p; return v; }

/* Усреднение до n корзин, чтобы SVG оставался лёгким. Разрывы сохраняются (null). */
function downsample(pts, n, keys) {
  if (pts.length <= n) return pts;
  const t0 = pts[0].t, span = pts[pts.length - 1].t - t0, out = [];
  let cur = null, idx = -1;
  for (const p of pts) {
    const i = Math.min(n - 1, Math.floor((p.t - t0) / span * n));
    if (i !== idx) { if (cur) out.push(fin(cur)); cur = { t: 0, c: 0, s: {}, k: {} }; idx = i; }
    cur.t += p.t; cur.c++;
    for (const k of keys) if (p[k] != null) { cur.s[k] = (cur.s[k] || 0) + p[k]; cur.k[k] = (cur.k[k] || 0) + 1; }
  }
  if (cur) out.push(fin(cur));
  return out;
  function fin(c) { const o = { t: c.t / c.c }; for (const k of keys) o[k] = c.k[k] ? c.s[k] / c.k[k] : null; return o; }
}

/* Универсальный график по времени: линии/области, левая и правая ось, подсказка при наведении. */
function timeChart(box, o) {
  const W = box.clientWidth || 380, H = o.height || 128, L = 32, R = o.rmax ? 30 : 8, T = 8, B = 16;
  const { t0, t1 } = o, span = Math.max(1, t1 - t0);
  const x = t => L + (t - t0) / span * (W - L - R);
  const yl = v => T + (1 - (v - (o.lmin || 0)) / (o.lmax - (o.lmin || 0))) * (H - T - B);
  const yr = v => T + (1 - v / o.rmax) * (H - T - B);
  const path = (pts, key, y) => {
    let d = '', prev = null;
    for (const p of pts) {
      if (p[key] == null) { prev = null; continue; }
      d += `${prev == null || p.t - prev > GAP * 1.5 ? 'M' : 'L'}${x(p.t).toFixed(1)},${y(p[key]).toFixed(1)}`;
      prev = p.t;
    }
    return d;
  };
  let g = '';
  for (let i = 0; i <= 3; i++) {
    const v = (o.lmin || 0) + (o.lmax - (o.lmin || 0)) * i / 3, yy = yl(v);
    g += `<line x1="${L}" x2="${W - R}" y1="${yy}" y2="${yy}"/><text x="${L - 6}" y="${yy + 3}" text-anchor="end">${o.lfmt ? o.lfmt(v) : Math.round(v)}</text>`;
    if (o.rmax) g += `<text x="${W - R + 5}" y="${yr(o.rmax * i / 3) + 3}">${Math.round(o.rmax * i / 3)}${o.runit || ''}</text>`;
  }
  const ticks = o.ticks || 3;
  for (let i = 0; i < ticks; i++) {
    const t = t0 + span * i / (ticks - 1);
    g += `<text x="${x(t)}" y="${H - 2}" text-anchor="${i === 0 ? 'start' : i === ticks - 1 ? 'end' : 'middle'}">${hm(t)}</text>`;
  }
  let body = '', defs = '';
  o.series.forEach((s, i) => {
    const y = s.axis === 'r' ? yr : yl;
    const pts = s.pts || o.pts;
    if (s.area) {
      defs += `<linearGradient id="${box.id}g${i}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" style="stop-color:${s.color};stop-opacity:.42"/><stop offset="1" style="stop-color:${s.color};stop-opacity:.02"/></linearGradient>`;
      // область строим по непрерывным отрезкам
      let seg = [], prev = null;
      const flush = () => { if (seg.length > 1) body += `<path d="M${x(seg[0].t)},${yl(o.lmin || 0)}${seg.map(p => `L${x(p.t).toFixed(1)},${y(p[s.key]).toFixed(1)}`).join('')}L${x(seg[seg.length - 1].t)},${yl(o.lmin || 0)}Z" fill="url(#${box.id}g${i})"/>`; seg = []; };
      for (const p of pts) { if (p[s.key] == null || (prev != null && p.t - prev > GAP * 1.5)) flush(); if (p[s.key] != null) seg.push(p); prev = p.t; }
      flush();
    }
    body += `<path d="${path(pts, s.key, y)}" fill="none" style="stroke:${s.color}" stroke-width="${s.width || 1.6}" ${s.dash ? `stroke-dasharray="${s.dash}"` : ''}/>`;
  });
  // световые стебли: зажигаются у курсора и гаснут следом за ним
  function stems() {
    let out = '', j = 0;
    for (let sx = L + 2; sx < W - R; sx += 5) {
      while (j < o.pts.length - 1 && x(o.pts[j + 1].t) <= sx) j++;
      const p = o.pts[j];
      if (!p || Math.abs(x(p.t) - sx) > 6) continue;
      const [k, c] = o.stems.reduce((a, b) => (p[b[0]] || 0) > (p[a[0]] || 0) ? b : a);
      if (p[k] > 0) out += `<line class="stem" data-x="${sx}" x1="${sx}" x2="${sx}" y1="${H - B}" y2="${yl(p[k]).toFixed(1)}" style="stroke:${c}"/>`;
    }
    return out;
  }
  box.innerHTML = `<svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none"><defs>${defs}</defs><g class="grid">${g}</g>${o.extra ? o.extra({ x, yl, yr, W, H, L, R, T, B }) : ''}${body}${o.stems ? stems() : ''}
    <line class="cursor" x1="0" x2="0" y1="${T}" y2="${H - B}" style="display:none"/></svg><div class="tip hidden"></div>`;
  if (o.tip) attachTip(box, o.pts, x, L, W - R, o.tip);
}

function attachTip(box, pts, x, l, r, fmt) {
  const svg = box.querySelector('svg'), cur = box.querySelector('.cursor'), tip = box.querySelector('.tip');
  const stems = [...box.querySelectorAll('.stem')];
  box.onmousemove = e => {
    const rc = box.getBoundingClientRect(), mx = (e.clientX - rc.left) * (svg.viewBox.baseVal.width / rc.width);
    if (mx < l || mx > r || !pts.length) return box.onmouseleave();
    let best = pts[0];
    for (const p of pts) if (Math.abs(x(p.t) - mx) < Math.abs(x(best.t) - mx)) best = p;
    const px = x(best.t);
    for (const s of stems) { const k = Math.max(0, 1 - Math.abs(s.dataset.x - mx) / 34); s.classList.toggle('hit', k > 0); s.style.opacity = k ? (k * .95).toFixed(2) : 0; }
    cur.setAttribute('x1', px); cur.setAttribute('x2', px); cur.style.display = '';
    tip.innerHTML = `<b>${hm(best.t)}</b>${fmt(best)}`;
    tip.classList.remove('hidden');
    const left = px / svg.viewBox.baseVal.width * rc.width;
    tip.style.left = Math.min(rc.width - tip.offsetWidth - 2, Math.max(2, left + 10)) + 'px';
  };
  box.onmouseleave = () => { for (const s of stems) { s.classList.remove('hit'); s.style.opacity = 0; } cur.style.display = 'none'; tip.classList.add('hidden'); };
}
const tipRow = (c, n, v) => `<div><i style="background:${c}"></i>${n}<span>${v}</span></div>`;

/* ---------- отдельные графики ---------- */
function rangePts(hist, hours) {
  const now = Date.now() / 1000, from = now - hours * 3600;
  return hist.filter(p => p.t >= from);
}

function chartPower(box, pts, hours) {
  if (pts.length < 2) return empty(box);
  const d = downsample(pts, 320, ['in', 'out', 'soc']);
  const now = Date.now() / 1000;
  timeChart(box, {
    pts: d, t0: Math.min(d[0].t, now - hours * 3600 * .02), t1: now,
    lmax: niceMax(Math.max(50, ...d.map(p => Math.max(p.in || 0, p.out || 0)))), rmax: 100, runit: '%',
    stems: [['in', 'var(--done)'], ['out', 'var(--out)']],
    series: [{ key: 'in', color: 'var(--done)', area: 1 }, { key: 'out', color: 'var(--out)', area: 1 }, { key: 'soc', color: 'var(--warn)', axis: 'r', dash: '4 3', width: 1.4 }],
    tip: p => tipRow('var(--done)', 'вход', `${nfc(p.in)} Вт`) + tipRow('var(--out)', 'выход', `${nfc(p.out)} Вт`) + tipRow('var(--warn)', 'заряд', `${nfc(p.soc)}%`),
  });
}

function chartSoc(box, info, pts, hours, v) {
  if (pts.length < 2 || !v || v.soc == null) { info.textContent = ''; return empty(box); }
  const d = downsample(pts, 320, ['soc']);
  const now = Date.now() / 1000, lim = v.limits || {};
  const net = (v.w_in || 0) - (v.w_out || 0);
  const target = net > 3 ? (lim.max_soc || 100) : net < -3 ? (lim.min_soc || 0) : null;
  let fc = null, txt;
  if (target != null && v.capacity_wh && Math.abs(target - v.soc) > .5) {
    const hrs = Math.abs(target - v.soc) / 100 * v.capacity_wh / Math.abs(net);
    fc = { t: now + hrs * 3600, soc: target };
    txt = net > 0 ? `При текущей мощности ${target < 100 ? `до ${target}%` : 'полная'} к <b>${hm(fc.t)}</b> (через ${dur(hrs * 3600)})`
      : `При текущей нагрузке ${nfc(v.w_out)} Вт хватит до <b>${hm(fc.t)}</b> (${dur(hrs * 3600)})`;
  } else txt = v.soc >= 99 ? 'Батарея полная' : target == null ? 'Нагрузки нет — заряд держится' : '';
  // скорость за последний час
  const hr = pts.filter(p => p.t >= now - 3600 && p.soc != null);
  if (hr.length > 10) {
    const dv = hr[hr.length - 1].soc - hr[0].soc, dt = (hr[hr.length - 1].t - hr[0].t) / 3600;
    if (dt > .3) txt += ` · за час ${dv >= 0 ? '+' : ''}${nfc(dv / dt, 1)}%/ч`;
  }
  info.innerHTML = txt;
  const ext = Math.min(fc ? fc.t - now : 0, hours * 3600 * .35);
  const t1 = now + Math.max(ext, hours * 3600 * .04);
  const proj = fc ? [{ t: now, soc: v.soc }, { t: now + ext, soc: v.soc + (fc.soc - v.soc) * (ext / (fc.t - now)) }] : [];
  timeChart(box, {
    pts: d, t0: Math.min(d[0].t, now - hours * 3600), t1, lmax: 100, lfmt: x => Math.round(x) + '%', ticks: 4,
    series: [{ key: 'soc', color: socCss(v.soc), area: 1 }, ...(fc ? [{ key: 'soc', pts: proj, color: socCss(v.soc), dash: '3 4', width: 2 }] : [])],
    extra: ({ x, yl, H, B, T }) => `<line x1="${x(now)}" x2="${x(now)}" y1="${T}" y2="${H - B}" class="now"/>` +
      (lim.min_soc ? `<line x1="${x(d[0].t)}" x2="${x(t1)}" y1="${yl(lim.min_soc)}" y2="${yl(lim.min_soc)}" class="limit"/>` : ''),
    tip: p => tipRow(socCss(p.soc), 'заряд', `${nfc(p.soc, 1)}%`),
  });
}
const socCss = s => s == null ? 'var(--faint)' : s < 15 ? 'var(--late)' : s < 35 ? 'var(--warn)' : 'var(--done)';

/* Сеть за сутки: полоса «есть/нет», отключения, суммарное время без света */
function gridSegments(hist) {
  const now = Date.now() / 1000, from = now - 24 * 3600, segs = [];
  let cur = null;
  for (const p of hist) {
    if (p.t < from) continue;
    const st = p.vin == null ? 'na' : p.vin > 20 ? 'on' : 'off';
    if (cur && (st !== cur.st || p.t - cur.end > GAP)) {
      if (p.t - cur.end > GAP) { segs.push(cur); cur = { st: 'na', start: cur.end, end: p.t }; }
      if (st !== cur.st) { segs.push(cur); cur = null; }
    }
    if (!cur) cur = { st, start: p.t - STEP, end: p.t }; else cur.end = p.t;
  }
  if (cur) segs.push(cur);
  return { segs, from, now };
}
function chartGrid(box, stats, list, hist, v) {
  const { segs, from, now } = gridSegments(hist);
  if (!segs.length) { stats.innerHTML = ''; list.innerHTML = ''; return empty(box, 'Нет данных о сети за сутки'); }
  const W = box.clientWidth || 380, H = 46, x = t => (t - from) / (now - from) * W;
  let bars = '';
  for (const s of segs) bars += `<rect x="${x(Math.max(s.start, from)).toFixed(1)}" y="6" width="${Math.max(1, x(s.end) - x(Math.max(s.start, from))).toFixed(1)}" height="20" rx="2" class="g-${s.st}"><title>${s.st === 'on' ? 'сеть есть' : s.st === 'off' ? 'нет сети' : 'нет данных'}: ${hm(s.start)}–${hm(s.end)}</title></rect>`;
  let ticks = '';
  const d0 = new Date(from * 1000); d0.setMinutes(0, 0, 0);
  for (let t = d0.getTime() / 1000 + 3600; t < now; t += 3600) {
    const h = new Date(t * 1000).getHours();
    const anchor = x(t) < 18 ? 'start' : x(t) > W - 18 ? 'end' : 'middle';
    if (h % 6 === 0) ticks += `<line x1="${x(t)}" x2="${x(t)}" y1="28" y2="32"/><text x="${x(t)}" y="43" text-anchor="${anchor}">${String(h).padStart(2, '0')}:00</text>`;
  }
  box.innerHTML = `<svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none">${bars}<g class="grid">${ticks}</g></svg>`;
  const offs = segs.filter(s => s.st === 'off');
  const offTime = offs.reduce((a, s) => a + (s.end - Math.max(s.start, from)), 0);
  const onTime = segs.filter(s => s.st === 'on').reduce((a, s) => a + (s.end - Math.max(s.start, from)), 0);
  const last = segs[segs.length - 1];
  const nowTxt = v && v.ac_in ? (v.ac_in.v > 20 ? `${nfc(v.ac_in.v)}<small>В</small>${v.ac_in.hz ? ` ${nfc(v.ac_in.hz)}<small>Гц</small>` : ''}` : 'нет сети') : '—';
  stats.innerHTML = [
    [`Сейчас${last && last.st !== 'na' ? ` · ${dur(now - last.start)}` : ''}`, nowTxt],
    ['Отключений', `${offs.length}`],
    ['Без сети', offTime ? dur(offTime) : '0 мин'],
    ['Со светом', onTime + offTime ? `${Math.round(onTime / (onTime + offTime) * 100)}%` : '—'],
  ].map(([k, val]) => `<div class="stat"><span>${k}</span><b>${val}</b></div>`).join('');
  list.innerHTML = offs.slice(-4).reverse().map(s => `<div class="ev"><i class="g-off"></i>${hm(s.start)} – ${s === last ? 'сейчас' : hm(s.end)}<span>${dur(s.end - s.start)}</span></div>`).join('')
    || '<div class="ev muted">За сутки отключений не было</div>';
}

/* Энергия по часам за сутки: получено вверх, отдано вниз */
function chartEnergy(box, totals, hist) {
  const now = Date.now() / 1000, h0 = Math.floor(now / 3600) * 3600, hours = [];
  for (let i = 23; i >= 0; i--) hours.push({ t: h0 - i * 3600, in: 0, out: 0, sun: 0, n: 0 });
  let prev = null;
  for (const p of hist) {
    const dt = prev ? Math.min(p.t - prev, GAP) : STEP; prev = p.t;
    const i = Math.floor((p.t - (h0 - 23 * 3600)) / 3600);
    if (i < 0 || i > 23) continue;
    hours[i].in += (p.in || 0) * dt / 3600; hours[i].out += (p.out || 0) * dt / 3600; hours[i].sun += (p.sun || 0) * dt / 3600; hours[i].n++;
  }
  const sum = k => hours.reduce((a, h) => a + h[k], 0);
  totals.innerHTML = [['Получено', sum('in'), 'var(--done)'], ['Отдано', sum('out'), 'var(--out)'], ['От солнца', sum('sun'), 'var(--warn)']]
    .map(([k, wh, c]) => `<div class="stat"><span><i class="sw" style="background:${c}"></i>${k}</span><b>${wh >= 1000 ? nfc(wh / 1000, 2) + '<small>кВт·ч</small>' : nfc(wh) + '<small>Вт·ч</small>'}</b></div>`).join('');
  if (!hours.some(h => h.n)) return empty(box);
  const W = box.clientWidth || 380, H = 130, L = 32, T = 6, B = 16, mid = (H - B + T) / 2;
  const mx = niceMax(Math.max(10, ...hours.map(h => Math.max(h.in, h.out))));
  const bw = (W - L - 4) / 24, sc = v => v / mx * (mid - T);
  let g = `<line x1="${L}" x2="${W}" y1="${mid}" y2="${mid}"/>`;
  g += `<text x="${L - 6}" y="${T + 8}" text-anchor="end">${nfc(mx)}</text><text x="${L - 6}" y="${mid + 3}" text-anchor="end">0</text><text x="${L - 6}" y="${H - B}" text-anchor="end">${nfc(mx)}</text>`;
  let bars = '';
  hours.forEach((h, i) => {
    const x = L + 2 + i * bw, hh = new Date(h.t * 1000).getHours();
    bars += `<g class="hb"><rect x="${x + 1}" y="${mid - sc(h.in)}" width="${bw - 2}" height="${sc(h.in)}" rx="1.5" style="fill:var(--done)"/>`
      + (h.sun > 1 ? `<rect x="${x + 1}" y="${mid - sc(h.sun)}" width="${bw - 2}" height="${sc(h.sun)}" rx="1.5" style="fill:var(--warn)"/>` : '')
      + `<rect x="${x + 1}" y="${mid}" width="${bw - 2}" height="${sc(h.out)}" rx="1.5" style="fill:var(--out)"/></g>`;
    if (hh % 6 === 0) g += `<text x="${x + bw / 2}" y="${H - 2}" text-anchor="middle">${String(hh).padStart(2, '0')}</text>`;
  });
  box.innerHTML = `<svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none"><g class="grid">${g}</g>${bars}</svg><div class="tip hidden"></div>`;
  // столбики до курсора горят, остальные гаснут; в подсказке час и сумма с начала суток на графике
  const gs = [...box.querySelectorAll('.hb')], tip = box.querySelector('.tip'), two = n => String(n % 24).padStart(2, '0');
  box.onmousemove = e => {
    const rc = box.getBoundingClientRect(), i = Math.floor(((e.clientX - rc.left) * W / rc.width - L - 2) / bw);
    if (i < 0 || i > 23) return box.onmouseleave();
    gs.forEach((x, n) => { x.classList.toggle('dim', n > i); x.classList.toggle('cur', n === i); });
    const h = hours[i], hh = new Date(h.t * 1000).getHours(), upTo = k => hours.slice(0, i + 1).reduce((a, x) => a + x[k], 0);
    tip.innerHTML = `<b>${two(hh)}:00–${two(hh + 1)}:00</b>` + tipRow('var(--done)', 'получено', `${nfc(h.in)} Вт·ч`) + (h.sun > 1 ? tipRow('var(--warn)', 'солнце', `${nfc(h.sun)} Вт·ч`) : '')
      + tipRow('var(--out)', 'отдано', `${nfc(h.out)} Вт·ч`) + `<b style="margin:5px 0 0">всего к этому часу: +${nfc(upTo('in'))} / −${nfc(upTo('out'))} Вт·ч</b>`;
    tip.classList.remove('hidden');
    const px = (L + 2 + (i + 1) * bw) / W * rc.width, w = tip.offsetWidth;
    tip.style.left = Math.max(2, px + w + 8 > rc.width ? px - bw - w - 8 : px + 8) + 'px';
  };
  box.onmouseleave = () => { gs.forEach(x => x.classList.remove('dim', 'cur')); tip.classList.add('hidden'); };
}

/* Куда уходит энергия и откуда берётся: кольцо из капсул. Наведённая растёт, остальные гаснут, в центре её число. */
const LOAD_IC = {                     // поле 16×16
  ac: 'M5 1h1.6v3.2h2.8V1H11v3.2h1.2V7a4.2 4.2 0 0 1-3.4 4.1V15H7.2v-3.9A4.2 4.2 0 0 1 3.8 7V4.2H5z',
  usb: 'M5 1h6v5h1v4a3 3 0 0 1-3 3v2H7v-2a3 3 0 0 1-3-3V6h1zM6.5 2.5V6h3V2.5z',
  car: 'M4.4 3h7.2l1.5 4 1 .8V13h-2v-1.5H3.9V13h-2V7.8l1-.8zM5.4 4.5 4.6 7h6.8l-.8-2.5z',
  bat: 'M6 1h4v1.5h1.5a1 1 0 0 1 1 1V14a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1V3.5a1 1 0 0 1 1-1H6z',
  loss: 'M8 1c.6 3 4 4.4 4 8.4A4 4 0 0 1 8 14a4 4 0 0 1-4-4.4c0-1.8 1-2.8 1.7-3.8.3 1 .8 1.5 1.3 1.7C6.7 5 7 3 8 1z',
};
function loadParts(v, hist) {
  if (chartLoad.mode === 'day') {                                     // средняя мощность × время, Вт·ч
    const e = { in: 0, sun: 0, ac: 0, usb: 0, car: 0 }; let prev = null;
    for (const p of hist) { const h = (prev ? Math.min(p.t - prev, GAP) : STEP) / 3600; prev = p.t; for (const k in e) e[k] += (p[k] || 0) * h; }
    return { unit: 'Вт·ч', all: 'отдано за 24 ч', to: [['AC розетки', e.ac, '--out', 'ac'], ['USB', e.usb, '--recv', 'usb'], ['12 В авто', e.car, '--p75', 'car']],
      from: [['Сеть', Math.max(0, e.in - e.sun), '--done'], ['Солнце', e.sun, '--warn']] };
  }
  const win = v.w_in || 0, bw = v.battery.w || 0;
  // ток батареи приходит отдельным сообщением: пока он не согласуется с мощностью входа и выхода, верим им
  const toBat = v.mode === 'charging' ? Math.min(Math.max(0, bw || win - v.w_out), Math.max(0, win - v.w_out)) : 0;
  const fromBat = v.mode === 'discharging' ? Math.max(0, -bw, v.w_out - win) : 0;
  const loss = Math.max(0, win + fromBat - v.w_out - toBat);
  return { unit: 'Вт', all: 'всего сейчас',
    to: [['AC розетки', v.ac_out.w || 0, '--out', 'ac'], ['USB', (v.usb_a || 0) + (v.usb_c || 0), '--recv', 'usb'], ['12 В авто', v.car.w || 0, '--p75', 'car'],
      ['В батарею', toBat, '--done', 'bat'], ['Сама станция', loss, '--late', 'loss']],
    from: [['Сеть', v.ac_in.w || 0, '--done'], ['Солнце', v.solar.w || 0, '--warn'], ['Батарея', fromBat, '--muted']] };
}
function chartLoad(box, legend, v, hist) {
  const { unit: u, all, to, from } = loadParts(v, hist), total = to.reduce((a, p) => a + p[1], 0);
  const R = 58, C = 74, TAU = Math.PI * 2, cap = 20 / R, least = cap + .06;     // каждой капсуле — место под скругления и просвет
  const on = to.map((p, i) => i).filter(i => total && to[i][1] / total >= .005);
  const ang = on.map(i => Math.max(least, to[i][1] / total * TAU)), over = ang.reduce((a, x) => a + x, 0) - TAU;
  const free = ang.reduce((a, x) => a + x - least, 0);                // мелким добавили — у крупных убираем поровну
  const pt = a => `${(C + R * Math.sin(a)).toFixed(2)} ${(C - R * Math.cos(a)).toFixed(2)}`;
  let a0 = 0, arcs = '';
  on.forEach((i, n) => {
    const w = on.length === 1 ? TAU : ang[n] - (free ? over * (ang[n] - least) / free : 0), from = a0 + cap / 2, to_ = a0 + w - cap / 2, mid = a0 + w / 2;
    const d = on.length === 1 ? `M${pt(0)}A${R} ${R} 0 1 1 ${pt(Math.PI)}A${R} ${R} 0 1 1 ${pt(0)}` : `M${pt(from)}A${R} ${R} 0 ${to_ - from > Math.PI ? 1 : 0} 1 ${pt(to_)}`;
    arcs += `<path class="seg-a" data-i="${i}" d="${d}" style="stroke:var(${to[i][2]})"/><path class="seg-i" data-i="${i}" d="${LOAD_IC[to[i][3]]}" transform="translate(${pt(on.length === 1 ? 0 : mid)}) scale(.78) translate(-8 -8)"/>`;
    a0 += w;
  });
  box.innerHTML = `<svg viewBox="0 0 148 148">${on.length ? arcs : `<circle cx="${C}" cy="${C}" r="${R}" fill="none" stroke-width="15" style="stroke:var(--well)"/>`}
    <text x="${C}" y="${C + 5}" text-anchor="middle" class="big"></text><text x="${C}" y="${C + 21}" text-anchor="middle" class="small"></text></svg>`;
  const val = x => u !== 'Вт' && x >= 10000 ? [nfc(x / 1000, 1), 'кВт·ч'] : [nfc(x), u], pct = x => total ? Math.round(x / total * 100) : 0;
  const line = ([n, w, c], i) => `<div class="lg" ${i == null ? '' : `data-i="${i}"`}><i style="background:var(${c})"></i><span>${n}</span><b>${val(w)[0]}<small>${val(w)[1]}</small></b><em>${i == null ? '' : pct(w) + '%'}</em></div>`;
  legend.innerHTML = to.map(line).filter((_, i) => i < 3 || to[i][1] >= 1).join('') + '<div class="lg-h">Откуда</div>' + from.filter((p, i) => !i || p[1] >= 1).map(p => line(p)).join('');
  const pick = i => {
    chartLoad.sel = i; const p = i == null || !to[i] ? null : to[i], [n, s] = val(p ? p[1] : total), svg = box.firstElementChild;
    svg.classList.toggle('picked', !!p && on.includes(i));
    for (const el of [...svg.querySelectorAll('[data-i]'), ...legend.querySelectorAll('[data-i]')]) el.classList.toggle('cur', !!p && +el.dataset.i === i);
    svg.querySelector('.big').textContent = n; svg.querySelector('.small').textContent = p ? `${s} · ${p[0]}` : `${s} ${all}`;
  };
  pick(chartLoad.sel);
  for (const el of [box, legend]) {
    el.onmouseover = e => { const t = e.target.closest('[data-i]'); pick(t ? +t.dataset.i : null); };
    el.onmouseleave = () => pick(null);
  }
}
chartLoad.mode = 'now'; chartLoad.sel = null;

/* Линия показателя внизу плитки */
function spark(tile, pts, key, color) {
  let svg = tile.querySelector('.spark');
  if (!svg) { svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg'); svg.setAttribute('class', 'spark'); svg.setAttribute('viewBox', '0 0 100 26'); svg.setAttribute('preserveAspectRatio', 'none'); tile.prepend(svg); }
  const d = downsample(pts, 60, [key]).filter(p => p[key] != null);
  if (d.length < 2) { svg.innerHTML = ''; return; }
  const ys = d.map(p => p[key]).filter(y => key !== 'vin' || y > 20), lo = key === 'vin' || key === 'tb' ? Math.min(...ys) - 4 : 0, hi = Math.max(...ys, lo + 10);
  const at = (p, i) => `${(i / (d.length - 1) * 100).toFixed(1)},${(24 - Math.max(0, (p[key] - lo) / (hi - lo)) * 22).toFixed(1)}`, line = d.map(at).join('L');
  svg.innerHTML = `<path d="M0,26L${line}L100,26Z" style="fill:var(${color});opacity:.45"/><path d="M${line}" fill="none" vector-effect="non-scaling-stroke" stroke-width="1.5" style="stroke:var(${color})"/>`;
}

function chartTemp(box, tag, pts) {
  const d = downsample(pts.filter(p => p.tb != null || p.ti != null), 240, ['tb', 'ti']);
  if (d.length < 2) { tag.textContent = ''; return empty(box); }
  const all = d.flatMap(p => [p.tb, p.ti]).filter(x => x != null);
  const lo = Math.floor(Math.min(...all) / 5) * 5, hi = Math.ceil(Math.max(...all) / 5) * 5 + 5;
  const mxB = Math.max(...d.map(p => p.tb ?? -99)), mxI = Math.max(...d.map(p => p.ti ?? -99));
  tag.textContent = `макс: батарея ${nfc(mxB)}°, инвертор ${nfc(mxI)}°`;
  timeChart(box, {
    pts: d, t0: d[0].t, t1: Date.now() / 1000, lmin: lo, lmax: hi, lfmt: x => Math.round(x) + '°', height: 110,
    series: [{ key: 'tb', color: 'var(--p75)', width: 1.8 }, { key: 'ti', color: 'var(--late)', width: 1.4, dash: '5 3' }],
    tip: p => tipRow('var(--p75)', 'батарея', `${nfc(p.tb)}°C`) + tipRow('var(--late)', 'инвертор', `${nfc(p.ti)}°C`),
  });
}

function empty(box, text = 'Накапливаю данные…') { box.innerHTML = `<div class="empty">${esc(text)}</div>`; }
