// Главный блок: стеклянный резервуар с водой, уровень равен заряду. Рисует видеокарта (WebGL).
// При зарядке в воду падают капли света, при разрядке искры поднимаются из неё и тают.
// Курсор гонит по поверхности волны, щелчок бросает камешек, кривую внизу можно провести мышью по времени.
const Hero = (() => {
  const FRAME = 42, N = 96, AMP = 24, DROPS = 6;           // ~24 кадра в секунду: виджет висит весь день и не должен греть процессор
  const st = { soc: 0, shown: 0, power: 0, dir: 0, scrub: null };
  const y = new Float32Array(N), v = new Float32Array(N), bytes = new Uint8Array(N), drops = [], dropU = new Float32Array(DROPS * 3);
  let gl = null, U = null, last = 0, clock = 0, started = false, paused = false, pal = null, awake = 0, nextDrop = 0, curve = null, hist = [], histKey = '';
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  const el = id => document.getElementById(id);
  const hex = s => /^#[0-9a-f]{6}$/i.test(s) ? [1, 3, 5].map(i => parseInt(s.slice(i, i + 2), 16) / 255) : [.4, .6, .9];
  const clamp = (x, a, b) => Math.max(a, Math.min(b, x));
  const surface = H => 12 + (1 - st.shown / 100) * (H - 18);                  // высота воды, px от верха

  const FRAG = `precision highp float;
uniform vec2 R; uniform float X, T, S, G, P, L; uniform vec3 A, B, K, D[${DROPS}]; uniform sampler2D W;
float h(vec2 p) { p = fract(p * vec2(.1031, .1030)); p += dot(p, p.yx + 33.33); return fract((p.x + p.y) * p.x); }
float n(vec2 x) { vec2 i = floor(x), f = fract(x); f = f * f * (3. - 2. * f);
  return mix(mix(h(i), h(i + vec2(1, 0)), f.x), mix(h(i + vec2(0, 1)), h(i + vec2(1, 1)), f.x), f.y); }
vec4 over(vec4 a, vec4 b) { return a + b * (1. - a.a); }
vec4 ink(vec3 c, float a) { a = clamp(a, 0., 1.); return vec4(c * a, a); }
float wall(float x) { return 5. * (exp(-x / 7.) + exp(-(R.x - x) / 7.)); }       // вода поднимается у стекла

void main() {
  vec2 p = vec2(gl_FragCoord.x, 0) / X; p.y = R.y - gl_FragCoord.y / X;
  float push = (texture2D(W, vec2(p.x / R.x, .5)).r * 255. - 128.) / 127. * ${AMP}., calm = .7 + .5 * abs(G) + .8 * P;
  float front = S + push - wall(p.x) + (sin(p.x * .021 + T * 1.1) * 1.5 + sin(p.x * .047 - T * 1.7) * .8) * calm;
  float back = S - 7. + push * .55 - wall(p.x) * .6 + (sin(p.x * .027 - T * .9 + 2.) * 1.4 + sin(p.x * .055 + T * 1.3) * .7) * calm;
  vec3 lit = mix(A, vec3(1), .55);
  vec4 o = ink(mix(A, vec3(1), .4), (.035 + .05 * L) * smoothstep(0., R.y, p.y + 40.));                 // воздух
  o = over(ink(lit, exp(-max(0., back - p.y) / 22.) * (.1 + .08 * P)), o);                            // отсвет над водой

  // дальняя кромка и плоскость поверхности между кромками
  float e = .75, plane = smoothstep(-e, e, p.y - back);
  o = over(ink(mix(mix(K, A, .62), mix(vec3(1), A, .34), L), plane * .8), o);
  o = over(ink(mix(lit, vec3(1), .3), smoothstep(1.5, 0., abs(p.y - back)) * .45), o);

  float d = p.y - front, k = d / max(40., R.y - S), wet = smoothstep(-e, e, d);
  if (wet > 0.) {
    vec3 hue = mix(A, B, clamp(.12 + k * .75 + (n(p * .012 + T * .08) - .5) * .5, 0., 1.));
    vec3 c = mix(mix(K, hue, mix(.56, .2, smoothstep(0., 1., k))), mix(vec3(1), hue, mix(.3, .5, k)), L);
    // солнечная сетка и косые лучи
    vec2 w = p * vec2(.028, .05) + vec2(T * .12, -T * .1 * G);
    float net = pow(1. - abs(2. * n(w + n(w * 1.6 + T * .18) * 1.7) - 1.), 5.);
    float ray = pow(n(vec2(p.x * .03 + p.y * .016 + T * .1, T * .07)), 2.5);
    c += mix(hue, vec3(1), .35) * (net * .34 * exp(-d / 46.) + ray * .3 * exp(-d / 95.)) * mix(1., .35, L);
    // свет, идущий вверх при зарядке и вниз при разрядке
    float run = pow(.5 + .5 * sin(d * .045 + T * 1.5 * G + n(vec2(p.x * .02, T * .2)) * 3.), 6.);
    c += hue * run * (.07 + .12 * P) * abs(G);
    for (int i = 0; i < 9; i++) {                                                                       // пузырьки
      float f = float(i), s = fract(T * (.05 + .06 * h(vec2(f, 3.))) * (1. + P) + h(vec2(f, 7.)));
      vec2 b = vec2(h(vec2(f, 1.)) * R.x + sin(T * .9 + f * 2.) * 4., mix(R.y + 4., S, s));
      float q = length(p - b) / (1.3 + 2.2 * h(vec2(f, 5.)));
      c += vec3(1) * (smoothstep(.45, 0., abs(q - .8)) * .4 + smoothstep(1., .7, q) * .1) * (1. - s * .5) * (.35 + .65 * abs(G));
    }
    o = over(ink(c, wet * mix(.95, .9, L)), o);
  }
  o = over(ink(lit, exp(-max(0., d) / 5.) * .4 * wet), o);
  o = over(ink(vec3(1), smoothstep(1.4, .1, abs(d)) * mix(.85, .95, L)), o);                            // светлая кромка воды

  for (int i = 0; i < ${DROPS}; i++) if (D[i].z > 0.) {                                                  // капли и искры
    vec2 q = p - D[i].xy; float tail = G > 0. ? clamp(-q.y / 22., 0., 1.) : clamp(q.y / 16., 0., 1.);
    float body = smoothstep(3.2, 1.6, length(q)), str = (1. - smoothstep(0., 1.7, abs(q.x))) * step(.001, tail) * (1. - tail) * .6;
    o = over(ink(mix(mix(A, vec3(1), .65), A, L * .7), (max(body, str) + exp(-length(q) / 6.) * .4) * D[i].z), o);
  }
  gl_FragColor = min(o, vec4(1));
}`;

  function setup() {
    gl = el('heroCv').getContext('webgl', { alpha: true, premultipliedAlpha: true, antialias: false, powerPreference: 'low-power' });
    document.body.classList.toggle('nogl', !gl);           // без видеокарты уровень рисует CSS
    if (!gl) return;
    const pr = gl.createProgram();
    for (const [type, src] of [[gl.VERTEX_SHADER, 'attribute vec2 a; void main() { gl_Position = vec4(a, 0., 1.); }'], [gl.FRAGMENT_SHADER, FRAG]]) {
      const s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s); gl.attachShader(pr, s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) console.error(gl.getShaderInfoLog(s));
    }
    gl.bindAttribLocation(pr, 0, 'a'); gl.linkProgram(pr); gl.useProgram(pr);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());      // профиль волны, ширина не степень двойки
    for (const [k, x] of [['MIN_FILTER', 'LINEAR'], ['MAG_FILTER', 'LINEAR'], ['WRAP_S', 'CLAMP_TO_EDGE'], ['WRAP_T', 'CLAMP_TO_EDGE']]) gl.texParameteri(gl.TEXTURE_2D, gl['TEXTURE_' + k], gl[x]);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    U = Object.fromEntries([...'RXTSGPLABKDW'].map(k => [k, gl.getUniformLocation(pr, k)]));
  }

  /* ---------- вода ---------- */
  const splash = (x, f, wide = 2.2) => {                    // x — доля ширины, f — сила толчка
    const c = x * (N - 1);
    for (let i = 0; i < N; i++) v[i] += f * Math.exp(-(((i - c) / wide) ** 2));
  };
  function swim(dt) {
    for (let left = dt; left > 1e-4; left -= 1 / 120) {
      const h = Math.min(left, 1 / 120);
      for (let i = 0; i < N; i++) v[i] += (((y[i - 1] ?? y[i]) + (y[i + 1] ?? y[i]) - 2 * y[i]) * 2600 - y[i] * 14 - v[i] * 1.5) * h;
      for (let i = 0; i < N; i++) y[i] = clamp(y[i] + v[i] * h, -AMP, AMP);
    }
  }
  function rain(dt, W, H) {
    const top = surface(H);
    if (st.dir && (nextDrop -= dt) <= 0 && drops.length < DROPS) {
      nextDrop = (1.5 - st.power) * (.6 + Math.random() * .8);
      const x = W * (.44 + Math.random() * .22);            // между надписями
      drops.push(st.dir > 0 ? { x, y: -6, v: 60, a: 1 } : { x, y: top + 34, v: -26, a: .01 });
    }
    for (let i = drops.length - 1; i >= 0; i--) {
      const d = drops[i], was = d.y;
      if (d.v > 0) {
        d.v += 420 * dt; d.y += d.v * dt;
        if (d.y >= top) { splash(d.x / W, 90 + 70 * st.power, 1.6); drops.splice(i, 1); }
      } else {
        d.y += d.v * dt; d.x += Math.sin(clock * 2 + i) * 6 * dt;
        if (was > top && d.y <= top) splash(d.x / W, -45, 1.4);
        d.a = d.y > top ? Math.min(1, d.a + dt * 2) : d.a - dt * .7;
        if (d.a <= 0 || d.y < -8) drops.splice(i, 1);
      }
    }
  }

  function draw() {
    const cv = el('heroCv'), W = cv.clientWidth, H = cv.clientHeight, k = Math.min(1.5, window.devicePixelRatio || 1);
    if (!gl || !W) return;
    const w = Math.round(W * k), h = Math.round(H * k);
    if (cv.width !== w || cv.height !== h) { cv.width = w; cv.height = h; }
    gl.viewport(0, 0, w, h);
    for (let i = 0; i < N; i++) bytes[i] = 128 + Math.round(y[i] / AMP * 127);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.LUMINANCE, N, 1, 0, gl.LUMINANCE, gl.UNSIGNED_BYTE, bytes);
    dropU.fill(0); drops.forEach((d, i) => dropU.set([d.x, d.y, d.a], i * 3));
    gl.uniform2f(U.R, W, H); gl.uniform3fv(U.D, dropU);
    const f = { X: k, T: clock, S: surface(H), G: st.dir, P: st.power, L: pal.light ? 1 : 0 };
    for (const n in f) gl.uniform1f(U[n], f[n]);
    gl.uniform3fv(U.A, pal.soc); gl.uniform3fv(U.B, pal.accent); gl.uniform3fv(U.K, pal.bg);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  function frame(now) {
    requestAnimationFrame(frame);
    const step = now < awake ? 16 : st.dir ? FRAME : FRAME * 2;       // под курсором вода плавная, в покое хватает 12 кадров
    if (now - last < step - 4) return;
    const dt = Math.min(.1, (now - last) / 1000);
    last = now;
    if (paused || document.hidden || el('hero').getBoundingClientRect().bottom <= 0) return;   // скрыт или прокручен за край — не рисуем
    const goal = st.scrub ?? st.soc, was = st.shown;
    st.shown += (goal - st.shown) * Math.min(1, dt * (st.scrub == null ? 3 : 9));
    if (still.matches) { st.shown = goal; y.fill(0); drops.length = 0; }
    else {
      const jump = st.shown - was, cv = el('heroCv');
      clock += dt;
      if (Math.abs(jump) > .3) for (let i = 0; i < N; i++) v[i] += jump * 5 * Math.sin(i / N * 6.283 + clock * 2);   // вода плещет, когда уровень меняется
      rain(dt, cv.clientWidth, cv.clientHeight); swim(dt);
    }
    draw();
  }

  /* ---------- кривая заряда за сутки ---------- */
  function drawCurve() {
    const box = el('heroCurve'), W = el('hero').clientWidth - 36, H = 58, key = [W, hist.length, hist.length && hist[hist.length - 1].t].join();
    if (key === histKey || W < 50) return;
    histKey = key; curve = null;
    const pts = downsample(hist, 160, ['soc']).filter(p => p.soc != null);
    box.classList.toggle('none', pts.length < 4);
    if (pts.length < 4) return;
    const t0 = pts[0].t, t1 = pts[pts.length - 1].t, x = t => 1 + (t - t0) / (t1 - t0) * (W - 8), yy = s => 5 + (1 - s / 100) * (H - 22);
    const line = pts.map(p => `${x(p.t).toFixed(1)},${yy(p.soc).toFixed(1)}`).join('L');
    const ticks = [0, 1, 2, 3].map(i => { const t = t0 + (t1 - t0) * i / 3; return `<text x="${x(t)}" y="${H - 1}" text-anchor="${['start', 'middle', 'middle', 'end'][i]}">${hm(t)}</text>`; }).join('');
    box.innerHTML = `<svg viewBox="0 0 ${W} ${H}"><path class="a" d="M${x(t0)},${H - 15}L${line}L${x(t1)},${H - 15}Z"/><path class="l" d="M${line}"/>${ticks}<circle r="4.5"/></svg>`;
    curve = { pts, x, yy, t0, t1, dot: box.querySelector('circle') };
    mark(pts[pts.length - 1]);
  }
  const mark = p => { curve.dot.setAttribute('cx', curve.x(p.t)); curve.dot.setAttribute('cy', curve.yy(p.soc)); };
  function scrubTo(e) {
    const r = el('heroCurve').getBoundingClientRect(), t = curve.t0 + clamp((e.clientX - r.left) / r.width, 0, 1) * (curve.t1 - curve.t0);
    const p = curve.pts.reduce((a, b) => Math.abs(b.t - t) < Math.abs(a.t - t) ? b : a);
    st.scrub = p.soc; awake = performance.now() + 2500; mark(p);
    cancelAnimationFrame(el('pct')._raf);
    el('pct').innerHTML = `${Math.round(p.soc)}<small>%</small>`;
    el('eta').textContent = `в ${hm(p.t)}`; el('etaSub').textContent = 'заряд в это время';
  }
  function listen() {
    const hero = el('hero'), box = el('heroCurve');
    let px = null, py = 0;
    hero.addEventListener('pointermove', e => {
      const r = hero.getBoundingClientRect(), x = (e.clientX - r.left) / r.width, yp = e.clientY - r.top;
      if (st.scrub == null && px != null && Math.abs(yp - surface(r.height)) < 26) {                  // провели у поверхности — пошла волна
        splash(x, clamp((yp - py) * 7 + Math.abs(x - px) * 260, -110, 110)); awake = performance.now() + 2500;
      }
      px = x; py = yp;
    });
    hero.addEventListener('pointerleave', () => { px = null; });
    hero.addEventListener('pointerdown', e => {
      if (e.button || e.target.closest('#heroCurve')) return;
      const r = hero.getBoundingClientRect(); splash((e.clientX - r.left) / r.width, 420, 2); awake = performance.now() + 3000;
    });
    box.addEventListener('pointerdown', e => { if (!e.button && curve) { box.setPointerCapture(e.pointerId); scrubTo(e); } });
    box.addEventListener('pointermove', e => { if (st.scrub != null && curve) scrubTo(e); });
    const back = () => {
      if (st.scrub == null) return;
      st.scrub = null; awake = performance.now() + 2500; el('pct')._v = null;
      if (curve) mark(curve.pts[curve.pts.length - 1]);
      if (lastState) render(lastState);
    };
    for (const n of ['pointerup', 'pointercancel', 'lostpointercapture']) box.addEventListener(n, back);
  }

  return {
    pause(on) { paused = on; },        // окно спрятано в трей: страница сама об этом не узнаёт
    scrubbing: () => st.scrub != null,
    set(v, fresh, points) {
      const live = fresh && (v.mode === 'charging' || v.mode === 'discharging'), w = v.mode === 'charging' ? v.w_in || 0 : v.w_out || 0;
      const dir = !live ? 0 : v.mode === 'charging' ? 1 : -1;
      if (dir !== st.dir) drops.length = 0;
      Object.assign(st, { soc: clamp(v.soc || 0, 0, 100), dir, power: live ? clamp(Math.log10(1 + w) / 3.2, 0, 1) : 0 });
      const c = n => hex(cssv(n));
      pal = { light: document.body.classList.contains('light'), soc: c(st.soc < 15 ? '--late' : st.soc < 35 ? '--warn' : '--done'), accent: c('--accent'), bg: c('--bg') };
      el('hero').style.setProperty('--p', st.soc);
      hist = points; if (st.scrub == null) drawCurve();
      if (!started) {
        started = true; setup(); listen(); requestAnimationFrame(frame);
        const cv = el('heroCv');
        cv.addEventListener('webglcontextlost', e => { e.preventDefault(); gl = null; });        // драйвер перезапустился
        cv.addEventListener('webglcontextrestored', setup);
      }
    },
  };
})();
