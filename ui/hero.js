// Главный блок: кольцо из лучей и световые дорожки позади него. Рисуется на двух canvas.
// Дорожки видны сквозь рифлёное стекло, под курсором рёбра расправляются.
// Дорожки — путь энергии: при зарядке свет стекает по стене и выходит к зрителю, при разрядке уходит вверх.
const Hero = (() => {
  const TAU = Math.PI * 2, TICKS = 100, FRAME = 42;      // ~24 кадра в секунду: виджет висит весь день и не должен греть процессор
  const st = { soc: 0, shown: 0, mode: '', w: 0, sun: false, fresh: false };
  let pal = null, lanes = [], base = null, baseKey = '', size = '', last = 0, clock = 0, started = false, paused = false;
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  const el = id => document.getElementById(id);
  const rgba = (c, a) => `rgba(${c[0]},${c[1]},${c[2]},${a})`;
  const mix = (a, b, k) => a.map((x, i) => Math.round(x + (b[i] - x) * k));
  const hex = s => /^#[0-9a-f]{6}$/i.test(s) ? [1, 3, 5].map(i => parseInt(s.slice(i, i + 2), 16)) : [120, 160, 220];
  const clamp = (x, a, b) => Math.max(a, Math.min(b, x));
  // псевдослучайные, но постоянные числа: дорожки не прыгают при перерисовке
  const rnd = n => { const x = Math.sin(n * 127.1 + 11.7) * 43758.5453; return x - Math.floor(x); };

  function palette() {
    const c = n => hex(cssv(n)), light = document.body.classList.contains('light');
    const soc = c(st.soc < 15 ? '--late' : st.soc < 35 ? '--warn' : '--done');
    return { light, soc, accent: c('--accent'), warn: c('--warn'), ink: c('--text'), bg: c('--bg'), hot: light ? mix(soc, [0, 0, 0], .25) : mix(soc, [255, 255, 255], .72) };
  }

  // Штрихи одного вида собираются в общий контур: полсотни вызовов вместо тысячи, отрисовка в разы дешевле
  function batch(c) {
    const m = new Map();
    return {
      path(col, a, w) {
        const key = `${rgba(col, a.toFixed(2))}|${w.toFixed(1)}`;
        let p = m.get(key); if (!p) m.set(key, p = new Path2D());
        return p;
      },
      flush() { for (const [k, p] of m) { const [s, w] = k.split('|'); c.strokeStyle = s; c.lineWidth = +w; c.stroke(p); } },
    };
  }
  const step = (x, n) => Math.round(x * n) / n;

  /* ---------- дорожки ---------- */
  function buildLanes(W, H) {
    const n = Math.round(clamp(W / 6, 30, 110)), cx = W * .5, half = W * .4, bend = H * .56, r = H * .16;
    lanes = [];
    for (let i = 0; i < n; i++) {
      const u = clamp((i + .5 + (rnd(i) - .5) * 1.3) / n, 0, 1) * 2 - 1, pts = [];
      for (let k = 0; k <= 6; k++) pts.push([cx + u * half, -4 + (bend + 4) * k / 6]);
      for (let k = 1; k <= 8; k++) {                                // скругление у пола
        const a = k / 8 * Math.PI / 2, d = (1 - Math.cos(a)) * .16;
        pts.push([cx + u * half * (1 + d * 1.1), bend + r * Math.sin(a)]);
      }
      for (let k = 1; k <= 10; k++) {                               // пол с перспективой
        const d = .16 + k / 10 * .95;
        pts.push([cx + u * half * (1 + d * 1.1), bend + r + (H - bend - r + 6) * Math.pow(k / 10, 1.25)]);
      }
      lanes.push({ pts, edge: (1 - .55 * u * u) * veil((cx + u * half) / W), tone: rnd(i + 300), seed: rnd(i + 70), speed: .7 + rnd(i + 150) * .7, len: .16 + rnd(i + 220) * .2, w: .7 + rnd(i + 400) * .7 });
    }
  }
  function at(p, s) {
    const f = clamp(s, 0, 1) * (p.length - 1), i = Math.min(p.length - 2, Math.floor(f)), k = f - i;
    return [p[i][0] + (p[i + 1][0] - p[i][0]) * k, p[i][1] + (p[i + 1][1] - p[i][1]) * k];
  }
  function tone(l) {
    const { soc, accent, warn, ink } = pal;
    if (l.tone < .14) return mix(soc, ink, .55);
    if (st.mode === 'charging') return l.tone < (st.sun ? .62 : .34) ? warn : soc;
    if (st.mode === 'discharging') return l.tone < .46 ? accent : l.tone < .62 ? warn : soc;
    return soc;
  }
  // Неподвижная часть дорожек рисуется один раз и дальше просто копируется
  function baseLayer(W, H, k, live, px) {
    const key = [size, px, live, st.mode, st.sun, pal.light, pal.soc, pal.accent].join();
    if (key === baseKey) return base;
    baseKey = key; base = document.createElement('canvas'); base.width = Math.round(W * px); base.height = Math.round(H * px);
    const c = base.getContext('2d'); c.scale(px, px); c.lineJoin = 'round';
    c.globalCompositeOperation = pal.light ? 'source-over' : 'lighter';
    for (const l of lanes) {
      c.beginPath(); l.pts.forEach(p => c.lineTo(p[0], p[1]));
      c.lineWidth = l.w * .8; c.strokeStyle = rgba(tone(l), (live ? .17 : .08) * l.edge * k); c.stroke();
    }
    return base;
  }
  // под текстом дорожки бледнее
  const veil = x => x < .32 ? 1 : x < .44 ? 1 - (x - .32) / .12 * .66 : x < .64 ? .35 : .35 + (x - .64) / .36 * .45;
  function drawLanes(c, W, H, px) {
    c.clearRect(0, 0, W, H);
    const live = st.fresh && (st.mode === 'charging' || st.mode === 'discharging'), dir = st.mode === 'discharging' ? -1 : 1;
    const power = clamp(Math.log10(1 + st.w) / 3.2, 0, 1), k = pal.light ? .62 : 1;
    c.drawImage(baseLayer(W, H, k, live, px), 0, 0, W, H);
    c.globalCompositeOperation = pal.light ? 'source-over' : 'lighter';
    c.lineCap = 'butt'; c.lineJoin = 'round';                      // с круглыми концами на стыках хвоста видны бусинки
    const pen = batch(c);
    for (const l of lanes) {
      if (!live) break;
      const col = tone(l), edge = l.edge;
      const lit = .45 + .55 * power;                                // чем больше ватт, тем больше дорожек с импульсами
      if (l.seed > lit) continue;
      for (let m = 0; m < 2; m++) {
        let q = (clock * .24 * l.speed * (.55 + power) + l.seed * 7.3 + m * .53) % 1;
        q = q * (1 + l.len);
        const N = 6;
        for (let j = 0; j < N; j++) {                               // хвост импульса гаснет
          const a = q - l.len * (j + 1) / N, b = q - l.len * j / N;
          if (b <= 0 || a >= 1) continue;
          const s0 = dir > 0 ? a : 1 - a, s1 = dir > 0 ? b : 1 - b, f = Math.pow(1 - j / N, 1.7) * edge * k;
          const pt = [0, .5, 1].map(z => at(l.pts, s0 + (s1 - s0) * z)), w = step(l.w, 4);
          const line = p => { p.moveTo(...pt[0]); p.lineTo(...pt[1]); p.lineTo(...pt[2]); };
          if (j < 2) line(pen.path(col, step(.1 * f, 40), w * 4.5));
          line(pen.path(j ? col : mix(col, pal.hot, .6), step(.8 * f, 12), w * 1.25));
        }
      }
    }
    pen.flush();
    c.globalCompositeOperation = 'source-over';
  }

  /* ---------- рифлёное стекло ---------- */
  const RIB = 13, reed = { x: -1, open: 0, buf: document.createElement('canvas'), rib: null, key: '' };
  function ribShade(H, px) {                                        // блик слева, тень справа
    const key = [H, px, pal.light].join();
    if (reed.key === key) return reed.rib;
    const r = document.createElement('canvas'); r.width = Math.ceil(RIB * px); r.height = 1;
    const c = r.getContext('2d'), g = c.createLinearGradient(0, 0, r.width, 0), [a, b] = pal.light ? [.5, .07] : [.07, .15];
    g.addColorStop(0, `rgba(255,255,255,${a})`); g.addColorStop(.35, 'rgba(255,255,255,0)'); g.addColorStop(.6, 'rgba(0,0,0,0)'); g.addColorStop(1, `rgba(0,0,0,${b})`);
    c.fillStyle = g; c.fillRect(0, 0, r.width, 1);
    reed.key = key; return reed.rib = r;
  }
  function drawReed(c, W, H, px) {
    const shade = ribShade(H, px);
    c.clearRect(0, 0, W, H);
    for (let x = 0; x < W; x += RIB) {
      const mid = x + RIB / 2, d = clamp(1 - Math.abs(mid - reed.x) / 64, 0, 1), k = 1 - reed.open * d * d * (3 - 2 * d);
      const w = RIB * (1 + 1.5 * k), sx = clamp(mid - w / 2, 0, W - w);     // ребро собирает в себя соседние дорожки
      c.drawImage(reed.buf, sx * px, 0, w * px, H * px, x, 0, RIB, H);
      if (k > .02) { c.globalAlpha = k; c.drawImage(shade, x, 0, RIB, H); c.globalAlpha = 1; }
    }
  }

  /* ---------- кольцо ---------- */
  function drawRing(c, S) {
    c.clearRect(0, 0, S, S);
    const m = S / 2, r0 = S * .325, room = S * .5 - 2 - r0, p = st.shown / 100, power = clamp(Math.log10(1 + st.w) / 3.2, 0, 1);
    const on = st.fresh && (st.mode === 'charging' || st.mode === 'discharging'), dir = st.mode === 'discharging' ? -1 : 1;
    const sweep = (clock * (.16 + .14 * power)) % 1;                // бегущая волна яркости
    c.lineCap = 'round';
    const pen = batch(c), width = Math.max(1.2, S / 100);
    for (let i = 0; i < TICKS; i++) {
      const q = (i + .5) / TICKS, a = q * TAU - Math.PI / 2, lit = q <= p;
      const wave = .5 + .28 * Math.sin(a * 3 + clock * .5) + .22 * Math.sin(a * 5 - clock * .34 + 1.3);
      let len = room * (.2 + .46 * wave * (.5 + .5 * power)), hot = 0;
      if (lit && on && p > 0) {
        let d = dir > 0 ? sweep * (p + .25) - q : q - (p - sweep * (p + .25));
        if (d >= 0 && d < .16) hot = Math.pow(1 - d / .16, 1.6);
        len += room * .2 * hot;
      }
      if (!lit) len *= .62;
      const tip = lit && p - q < 1 / TICKS + .001;                  // последний луч — текущий заряд
      const col = lit ? mix(mix(pal.soc, pal.accent, .42 * step(1 - q / Math.max(p, .01), 10)), pal.hot, Math.max(step(hot, 5) * .85, tip ? .9 : 0)) : pal.ink;
      const line = pen.path(col, step(lit ? .78 + .22 * Math.max(hot, tip ? 1 : 0) : .17, 20), width);
      const x = Math.cos(a), y = Math.sin(a), r1 = r0 + (tip ? Math.max(len, room * .62) : len);
      line.moveTo(m + x * r0, m + y * r0); line.lineTo(m + x * r1, m + y * r1);
    }
    pen.flush();
  }

  // Импульсы между значками: отдельная CSS-анимация перерисовывала бы окно на полной частоте монитора
  function drawFlow() {
    for (const id of ['flL', 'flR']) {
      const f = el(id); if (!f.classList.contains('on')) continue;
      f.firstElementChild.style.transform = `translateX(${((clock / (parseFloat(f.style.getPropertyValue('--dur')) * 1.6 || 1.6)) % 1 * 245 - 100).toFixed(1)}%)`;
    }
  }

  function fit(cv) {
    const k = Math.min(1.5, window.devicePixelRatio || 1), W = cv.clientWidth, H = cv.clientHeight;
    if (cv.width !== Math.round(W * k) || cv.height !== Math.round(H * k)) { cv.width = Math.round(W * k); cv.height = Math.round(H * k); }
    const c = cv.getContext('2d'); c.setTransform(k, 0, 0, k, 0, 0);
    return [c, W, H, k];
  }
  function draw() {
    const [c, W, H, px] = fit(el('heroCv')), [rc, S] = fit(el('ringCv'));
    if (!W || !S) return;
    if (size !== W + 'x' + H) { size = W + 'x' + H; buildLanes(W, H); }
    const b = reed.buf, bw = Math.round(W * px), bh = Math.round(H * px);
    if (b.width !== bw || b.height !== bh) { b.width = bw; b.height = bh; }
    const bc = b.getContext('2d'); bc.setTransform(px, 0, 0, px, 0, 0);
    drawLanes(bc, W, H, px); drawReed(c, W, H, px); drawRing(rc, S); drawFlow();
  }
  function frame(now) {
    const dt = Math.min(.1, (now - last) / 1000);
    if (now - last >= FRAME - 4) {
      last = now;
      if (!paused && !document.hidden && el('hero').getBoundingClientRect().bottom > 0) {   // скрыт или прокручен за край — не рисуем
        if (!still.matches) clock += dt;
        st.shown += (st.soc - st.shown) * Math.min(1, dt * 4);
        reed.open += ((reed.over ? 1 : 0) - reed.open) * Math.min(1, dt * 7);
        draw();
      }
    }
    requestAnimationFrame(frame);
  }

  return {
    pause(on) { paused = on; },        // окно спрятано в трей: страница сама об этом не узнаёт
    set(v, fresh) {
      Object.assign(st, { soc: clamp(v.soc || 0, 0, 100), mode: v.mode, fresh, sun: (v.solar.w || 0) > (v.ac_in.w || 0), w: v.mode === 'charging' ? v.w_in || 0 : v.w_out || 0 });
      pal = palette();
      if (!started) {
        started = true; requestAnimationFrame(frame);
        el('hero').addEventListener('mousemove', e => { reed.x = e.clientX - el('hero').getBoundingClientRect().left; reed.over = true; });
        el('hero').addEventListener('mouseleave', () => reed.over = false);
      }
    },
  };
})();
