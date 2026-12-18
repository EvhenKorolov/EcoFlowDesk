// Главный блок: стеклянный сосуд с жидким светом и шёлковые нити энергии. Рисует видеокарта (WebGL).
// При зарядке нити стягиваются в сосуд, при разрядке расходятся из него; уровень равен заряду.
const Hero = (() => {
  const FRAME = 42;                                        // ~24 кадра в секунду: виджет висит весь день и не должен греть процессор
  const st = { soc: 0, shown: 0, mode: '', w: 0, fresh: false, style: 'orb', power: 0, dir: 0 };
  let gl = null, U = null, last = 0, clock = 0, started = false, paused = false, pal = null;
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  const el = id => document.getElementById(id);
  const hex = s => /^#[0-9a-f]{6}$/i.test(s) ? [1, 3, 5].map(i => parseInt(s.slice(i, i + 2), 16) / 255) : [.4, .6, .9];
  const clamp = (x, a, b) => Math.max(a, Math.min(b, x));

  const FRAG = `precision highp float;
uniform vec2 R, C; uniform float Q, X, T, S, G, P, L, F; uniform vec3 A, B, K;
float h(vec2 p) { p = fract(p * vec2(.1031, .1030)); p += dot(p, p.yx + 33.33); return fract((p.x + p.y) * p.x); }
float n(vec2 x) { vec2 i = floor(x), f = fract(x); f = f * f * (3. - 2. * f);
  return mix(mix(h(i), h(i + vec2(1, 0)), f.x), mix(h(i + vec2(0, 1)), h(i + vec2(1, 1)), f.x), f.y); }
vec4 over(vec4 a, vec4 b) { return a + b * (1. - a.a); }
vec4 ink(vec3 c, float a) { a = clamp(a, 0., 1.); return vec4(c * a, a); }

// нити энергии; у сосуда сходятся в пучок
vec4 silk(vec2 p) {
  float dx = p.x - C.x, far = smoothstep(Q * .5, R.x * .62, abs(dx)), a = 0.; vec3 c = vec3(0);
  for (int i = 0; i < 6; i++) {
    float f = float(i), y = C.y + (f - 2.5) * 27. * far
      + (sin(p.x * .012 + f * 1.3 + T * .32) * (12. + 5. * f) + sin(p.x * .027 - T * .41 + f * 2.3) * 7.) * mix(.12, 1., far);
    float d = abs(p.y - y), go = pow(.5 + .5 * sin(p.x * (.017 + .003 * f) + T * G * (1.5 + 2.2 * P) + f * 2.4), 7.);
    float line = exp(-d * d / (1.3 + 3. * far)) * .75 + exp(-d / (5. + 13. * far)) * .24;
    float k = line * mix(.3, .2 + go * (.8 + .7 * P), abs(G)); vec3 col = mix(A, B, fract(f * .37 + .1));
    c += mix(col, vec3(1), go * .3 * (1. - L)) * k; a += k;
  }
  float text = mix(1., .42, smoothstep(C.x + Q, C.x + Q * 1.5, p.x));      // под текстом бледнее
  return vec4(c, a * mix(.45, .9, L)) * text * mix(1., .75, L);
}

vec3 liquid(vec2 q, float depth) {
  vec2 w = q * 2.6 + vec2(0, T * .35 * (G == 0. ? .3 : G));
  float a = n(w + n(w * 1.7 + T * .2) * 1.8), v = pow(1. - abs(a * 2. - 1.), 3.);
  vec3 hue = mix(A, B, clamp(.15 + depth * .55 + (a - .5) * .5, 0., 1.));
  return mix(hue * (.34 + .3 * a) + hue * v * (.3 + .3 * P) , mix(vec3(1), hue, .38 + .25 * a + .1 * v), L);
}

vec4 orb(vec2 q) {
  float r = length(q), z = sqrt(max(0., 1. - r * r)), rim = pow(1. - z, 2.6);
  vec4 o = silk(C + q * Q * mix(.5, 1.9, r * r * r)) * .9;                  // сквозь шар нити видны искажёнными
  o = over(o, ink(mix(K, vec3(1), L * .6), mix(.42, .35, L)));
  float ly = .88 - 1.76 * S, hw = sqrt(max(.001, 1. - ly * ly)), u = clamp(q.x / hw, -1., 1.);
  float lip = hw * .17 * sqrt(1. - u * u), amp = .4 + .6 * abs(G);
  float wave = (sin(q.x * 5. + T * 2.1) * .022 + sin(q.x * 9.5 - T * 2.9) * .012) * amp * (1. + P);
  float front = ly + lip + wave, back = ly - lip + wave * .5, e = 1.6 / Q;
  float bub = 0.;
  for (int i = 0; i < 7; i++) {                                             // пузырьки
    float f = float(i), s = fract(T * (.09 + .05 * h(vec2(f, 3.))) * (1. + P) * abs(G) + h(vec2(f, 7.)));
    vec2 b = vec2((h(vec2(f, 1.)) - .5) * 1.2 + sin(T + f * 2.) * .03, mix(.9, front, G < 0. ? 1. - s : s));
    float d = length(q - b) / (.018 + .03 * h(vec2(f, 5.))); bub += (smoothstep(1., .8, d) * .25 + smoothstep(.25, .0, abs(d - .85)) * .5) * sin(s * 3.1416);
  }
  vec3 body = liquid(q * (1. + r * r * .35), q.y - ly) * (1. + .5 * smoothstep(.55, 1., r) * (q.y * .7 + .3)) + vec3(1) * bub * .55 * abs(G);
  float rip = .5 + .5 * sin(length((q - vec2(0, ly)) * vec2(1, 5.5)) * 20. - T * 5. * G);
  vec3 top = mix(mix(A, vec3(1), .28 + .22 * rip * abs(G)), vec3(1), L * .35);
  if (S > .004) {
    o = over(ink(top, smoothstep(-e, e, q.y - back) * step(abs(q.x), hw) * .82), o);
    o = over(ink(body, smoothstep(-e, e, q.y - front) * .93), o);
    o.rgb += mix(A, vec3(1), .6) * exp(-pow((q.y - front) / .014, 2.)) * .55 * step(abs(q.x), hw) * o.a;
  }
  // стекло: край, окно-блик сверху, отсвет снизу
  vec2 s = q - vec2(-.34, -.6); s = vec2(s.x * .86 - s.y * .5, s.x * .5 + s.y * .86);
  float an = atan(q.y, q.x), win = smoothstep(1., .55, length(s * vec2(2.9, 7.5)));
  float arc = smoothstep(.035, .0, abs(r - .915)) * smoothstep(.75, .2, abs(an + 2.2)), low = smoothstep(.06, .0, abs(r - .9)) * smoothstep(.95, .1, abs(an - .9));
  o = over(ink(mix(vec3(1), A, .35), rim * .5 + smoothstep(.965, 1., r) * .35), o);
  o = over(ink(vec3(1), win * .4 + arc * .55), o); o = over(ink(mix(A, vec3(1), .5), low * .5), o);
  return o * smoothstep(1., 1. - 1.8 / Q, r);
}

// стеклянная трубка, по которой бежит свет
vec4 tube(vec2 q) {
  float r = length(q), t = (r - .845) / .145, e = 1. / Q / .145, a = fract(atan(q.x, -q.y) / 6.28318 + 1.), z = sqrt(max(0., 1. - t * t));
  vec4 o = ink(mix(K, vec3(1), L * .6), .38 * smoothstep(.72, .66, r));
  if (abs(t) < 1. + e) {
    float len = 6.28318 * .845, end = (S - a) * len / .1, cap = S >= .999 ? 1. : smoothstep(-.12, .12, end - (1. - sqrt(max(0., 1. - t * t * 1.9))));
    float inside = smoothstep(.74, .62, abs(t)) * cap * step(.002, S);
    float go = pow(.5 + .5 * sin((a * 3. - T * G * (.22 + .25 * P)) * 6.28318), 6.), sw = n(vec2(a * 26. - T * G * 1.4, t * 1.6 + T * .3));
    vec3 hue = mix(B, A, smoothstep(0., max(S, .05), a)), c = mix(hue * (.5 + .45 * sw), mix(vec3(1), hue, .7 + .2 * sw), L) + mix(hue, vec3(1), .6) * go * .75 * abs(G);
    vec4 g = ink(mix(K, vec3(1), .12 + L * .6), .4); g = over(ink(c, inside * .96), g);
    g = over(ink(mix(vec3(1), A, .3), pow(1. - z, 2.) * .42), g);
    g = over(ink(vec3(1), smoothstep(.2, .0, abs(t - .46 * sign(-q.y - q.x * .6))) * (.15 + .5 * abs(dot(normalize(q), vec2(.5, .86))))), g);
    o = over(g * smoothstep(1. + e, 1. - e, abs(t)), o);
  }
  return o;
}

void main() {
  vec2 p = vec2(gl_FragCoord.x, 0) / X; p.y = R.y - gl_FragCoord.y / X;
  vec2 q = (p - C) / Q; float r = length(q);
  vec4 o = silk(p) * (F > .5 ? smoothstep(.72, .85, r) : 1.);      // внутри трубки нити мешали бы цифрам
  o = over(o, ink(A, exp(-max(0., r - 1.) * 4.2) * (.16 + .16 * P) * step(1., r)));             // отсвет сосуда
  if (r < 1.02) { vec4 g = F > .5 ? tube(q) : orb(q); float m = smoothstep(1., 1. - 1.8 / Q, r); o = o * (1. - (F > .5 ? g.a : m)) + g; }
  gl_FragColor = min(o, vec4(1));
}`;

  function setup() {
    const cv = el('heroCv');
    gl = cv.getContext('webgl', { alpha: true, premultipliedAlpha: true, antialias: false, powerPreference: 'low-power' });
    document.body.classList.toggle('nogl', !gl);           // без видеокарты кольцо рисует CSS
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
    U = Object.fromEntries([...'RCQXTSGPLFABK'].map(k => [k, gl.getUniformLocation(pr, k)]));
  }

  function draw() {
    const cv = el('heroCv'), W = cv.clientWidth, H = cv.clientHeight, k = Math.min(1.5, window.devicePixelRatio || 1);
    if (!gl || !W) return;
    const w = Math.round(W * k), h = Math.round(H * k);
    if (cv.width !== w || cv.height !== h) { cv.width = w; cv.height = h; }
    const a = cv.getBoundingClientRect(), b = el('ring').getBoundingClientRect();
    gl.viewport(0, 0, w, h);
    gl.uniform2f(U.R, W, H); gl.uniform2f(U.C, b.left - a.left + b.width / 2, b.top - a.top + b.height / 2);
    const f = { Q: b.width / 2 - 5, X: k, T: clock, S: st.shown / 100, G: st.dir, P: st.power, L: pal.light ? 1 : 0, F: st.style === 'tube' ? 1 : 0 };
    for (const n in f) gl.uniform1f(U[n], f[n]);
    gl.uniform3fv(U.A, pal.soc); gl.uniform3fv(U.B, pal.accent); gl.uniform3fv(U.K, pal.bg);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  // Импульсы между значками: отдельная CSS-анимация перерисовывала бы окно на полной частоте монитора
  function drawFlow() {
    for (const id of ['flL', 'flR']) {
      const f = el(id); if (!f.classList.contains('on')) continue;
      f.firstElementChild.style.transform = `translateX(${((clock / (parseFloat(f.style.getPropertyValue('--dur')) * 1.6 || 1.6)) % 1 * 245 - 100).toFixed(1)}%)`;
    }
  }

  function frame(now) {
    requestAnimationFrame(frame);
    if (now - last < (st.dir ? FRAME : FRAME * 2) - 4) return;       // в покое хватает 12 кадров
    const dt = Math.min(.1, (now - last) / 1000);
    last = now;
    if (paused || document.hidden || el('hero').getBoundingClientRect().bottom <= 0) return;   // скрыт или прокручен за край — не рисуем
    if (!still.matches) clock += dt;
    st.shown += (st.soc - st.shown) * Math.min(1, dt * 3);
    draw(); drawFlow();
  }

  return {
    pause(on) { paused = on; },        // окно спрятано в трей: страница сама об этом не узнаёт
    style(s) { st.style = s; },
    set(v, fresh) {
      const live = fresh && (v.mode === 'charging' || v.mode === 'discharging'), w = v.mode === 'charging' ? v.w_in || 0 : v.w_out || 0;
      Object.assign(st, { soc: clamp(v.soc || 0, 0, 100), dir: !live ? 0 : v.mode === 'charging' ? 1 : -1, power: live ? clamp(Math.log10(1 + w) / 3.2, 0, 1) : 0 });
      const c = n => hex(cssv(n));
      pal = { light: document.body.classList.contains('light'), soc: c(st.soc < 15 ? '--late' : st.soc < 35 ? '--warn' : '--done'), accent: c('--accent'), bg: c('--bg') };
      el('ring').style.setProperty('--p', st.soc);
      if (!started) {
        started = true; setup(); requestAnimationFrame(frame);
        const cv = el('heroCv');
        cv.addEventListener('webglcontextlost', e => { e.preventDefault(); gl = null; });        // драйвер перезапустился
        cv.addEventListener('webglcontextrestored', setup);
      }
    },
  };
})();
