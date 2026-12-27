const $ = id => document.getElementById(id);
const tauri = window.__TAURI__?.core;
const invoke = (cmd, args) => tauri ? tauri.invoke(cmd, args) : Promise.resolve();
const pad = $('pad');
const controls = [...pad.querySelectorAll('.ctl')];

// ---- saved settings ----
const HAPTICS = [['Off', 0], ['Light', 10], ['Medium', 20], ['Strong', 40]];
const OPACITY = [1, 0.75, 0.5];
const fresh = () => ({ layout: {}, haptic: 2, opacity: 0, rumble: true });
let settings = fresh();
try { settings = { ...settings, ...JSON.parse(localStorage.getItem('settings')) }; } catch { /* keep defaults */ }
const save = () => localStorage.setItem('settings', JSON.stringify(settings));
const defaults = new Map(controls.map(c => [c, [+c.style.getPropertyValue('--x'), +c.style.getPropertyValue('--y')]]));

function apply() {
  for (const c of controls) {
    const [dx, dy] = defaults.get(c);
    const { x = dx, y = dy, s = 1 } = settings.layout[c.dataset.id] ?? {};
    c.style.setProperty('--x', x); c.style.setProperty('--y', y); c.style.setProperty('--s', s);
  }
  pad.style.setProperty('--opacity', OPACITY[settings.opacity]);
  const label = (name, text) => pad.querySelector(`[data-edit=${name}]`).textContent = text;
  label('opacity', `Opacity ${OPACITY[settings.opacity] * 100}%`);
  label('haptic', `Vibration ${HAPTICS[settings.haptic][0]}`);
  label('rumble', `Game rumble ${settings.rumble ? 'On' : 'Off'}`);
}

// ---- vibration ----
const vibrate = duration => invoke('plugin:haptics|vibrate', { duration }).catch(() => {});
let rumbling = null;
function rumble(on) {
  if (on && settings.rumble) {
    if (rumbling) return;
    vibrate(200);
    rumbling = setInterval(() => vibrate(200), 150);
  } else if (rumbling) {
    clearInterval(rumbling); rumbling = null;
    vibrate(1); // replaces, and so ends, the running vibration
  }
}
function click() {
  const ms = HAPTICS[settings.haptic][1];
  if (ms && !rumbling) vibrate(ms);
}

// ---- screens and connection ----
function show(screen) {
  for (const id of ['home', 'scanning', 'pad']) $(id).hidden = id !== screen;
  document.documentElement.classList.toggle('scan', screen === 'scanning');
}
function home(message = '') {
  releaseAll(); rumble(false); leaveEditor();
  $('message').textContent = message;
  $('again').hidden = !localStorage.getItem('code');
  show('home');
}
let session = 0;
async function connect(code) {
  const mine = ++session;
  $('message').textContent = 'Connecting…';
  const onEvent = new tauri.Channel();
  onEvent.onmessage = level => {
    if (mine !== session) return;
    if (level === null) home('Connection lost. Check the computer, then reconnect.');
    else rumble(level[0] > 0 || level[1] > 0);
  };
  try {
    await invoke('connect', { code, onEvent });
    localStorage.setItem('code', code);
    $('message').textContent = '';
    show('pad');
    $('status').textContent = 'Connected';
    setTimeout(() => $('status').textContent = '', 2000);
  } catch (e) {
    $('message').textContent = String(e);
  }
}
async function scan() {
  try {
    let { camera } = await invoke('plugin:barcode-scanner|check_permissions');
    if (camera !== 'granted') ({ camera } = await invoke('plugin:barcode-scanner|request_permissions'));
    if (camera !== 'granted') return home('Camera access is off. Allow it in Android settings, or type the code.');
    show('scanning');
    const { content } = await invoke('plugin:barcode-scanner|scan', { windowed: true, formats: ['QR_CODE'] });
    show('home');
    await connect(content);
  } catch (e) {
    home(String(e).includes('cancel') ? '' : String(e));
  }
}
$('scan').onclick = scan;
$('cancel').onclick = () => { invoke('plugin:barcode-scanner|cancel').catch(() => {}); home(); };
$('again').onclick = () => connect(localStorage.getItem('code'));
$('manual').onsubmit = e => { e.preventDefault(); connect($('typed').value); };

// ---- input ----
const touches = new Map(); // pointerId -> {ctl, bits, trigger, stick}
const axes = [0, 0, 0, 0];

function send() {
  let bits = 0; const triggers = [0, 0];
  for (const t of touches.values()) {
    bits |= t.bits;
    if (t.trigger !== undefined) triggers[t.trigger] = 255;
  }
  for (const c of controls) {
    if (c.dataset.b) c.classList.toggle('on', !!(bits & 1 << c.dataset.b));
    if (c.dataset.t) c.classList.toggle('on', triggers[c.dataset.t] > 0);
    for (const k of c.querySelectorAll('[data-b]')) k.classList.toggle('on', !!(bits & 1 << k.dataset.b));
  }
  invoke('input', { state: [bits & 255, bits >> 8, ...axes.map(v => v & 255), ...triggers] });
}

/** Updates one touch from its position. Returns true if something newly pressed. */
function track(t, e) {
  const { ctl } = t, r = ctl.getBoundingClientRect();
  const dx = e.clientX - r.x - r.width / 2, dy = e.clientY - r.y - r.height / 2;
  const before = t.bits;
  if (ctl.dataset.stick) {
    const i = +ctl.dataset.stick, max = r.width / 3;
    const k = Math.min(1, max / (Math.hypot(dx, dy) || 1)), x = dx * k, y = dy * k;
    axes[i * 2] = Math.round(x / max * 127); axes[i * 2 + 1] = Math.round(y / max * 127);
    const s = r.width / ctl.offsetWidth; // the knob moves inside the scaled stick
    ctl.firstElementChild.style.transform = `translate(${x / s}px,${y / s}px)`;
  } else if (ctl.dataset.id === 'dpad') {
    // Eight directions from the angle, so one thumb can roll and hold diagonals.
    t.bits = 0;
    if (Math.hypot(dx, dy) > r.width * 0.08) {
      const a = Math.atan2(dy, dx), slope = 0.38; // sin(22.5 degrees)
      if (Math.sin(a) < -slope) t.bits |= 1 << 11;
      if (Math.sin(a) > slope) t.bits |= 1 << 12;
      if (Math.cos(a) < -slope) t.bits |= 1 << 13;
      if (Math.cos(a) > slope) t.bits |= 1 << 14;
    }
  } else if (ctl.dataset.id === 'face') {
    // Slide from one action button to the next.
    const key = document.elementFromPoint(e.clientX, e.clientY)?.closest('[data-id=face] [data-b]');
    if (key) t.bits = 1 << key.dataset.b;
  }
  return (t.bits & ~before) !== 0;
}

function releaseAll() {
  touches.clear(); axes.fill(0);
  for (const c of controls) if (c.dataset.stick) { c.firstElementChild.style.transform = ''; c.classList.remove('on'); }
  send();
}

pad.addEventListener('pointerdown', e => {
  const ctl = e.target.closest('.ctl');
  if (editing) return startDrag(e, ctl);
  if (!ctl) return;
  if (ctl.dataset.stick && [...touches.values()].some(t => t.ctl === ctl)) return;
  const t = { ctl, bits: ctl.dataset.b ? 1 << ctl.dataset.b : 0, trigger: ctl.dataset.t };
  touches.set(e.pointerId, t);
  if (ctl.dataset.stick) ctl.classList.add('on');
  track(t, e); click(); send();
});
addEventListener('pointermove', e => {
  if (editing) return drag(e);
  const t = touches.get(e.pointerId);
  if (!t) return;
  const before = t.bits;
  if (track(t, e)) click();
  if (t.ctl.dataset.stick || t.bits !== before) send();
});
function up(e) {
  if (dragging?.id === e.pointerId) { dragging = null; save(); }
  const t = touches.get(e.pointerId);
  if (!t) return;
  touches.delete(e.pointerId);
  if (t.ctl.dataset.stick) {
    const i = +t.ctl.dataset.stick;
    axes[i * 2] = axes[i * 2 + 1] = 0;
    t.ctl.firstElementChild.style.transform = '';
    t.ctl.classList.remove('on');
  }
  send();
}
addEventListener('pointerup', up);
addEventListener('pointercancel', up);
addEventListener('contextmenu', e => e.preventDefault());
document.addEventListener('visibilitychange', () => { if (document.hidden) { releaseAll(); rumble(false); } });

// ---- customisation ----
let editing = false, selected = null, dragging = null;
function select(ctl) {
  selected?.classList.remove('selected');
  selected = ctl; ctl?.classList.add('selected');
  $('selected').textContent = ctl
    ? `Selected: ${ctl.getAttribute('aria-label') ?? ctl.textContent.trim()}`
    : 'Drag to move. Tap a control to resize it.';
}
const entry = c => settings.layout[c.dataset.id] ??= {};
function startDrag(e, ctl) {
  if (!ctl) return;
  select(ctl);
  const r = ctl.getBoundingClientRect();
  dragging = { id: e.pointerId, ctl, ox: e.clientX - r.x - r.width / 2, oy: e.clientY - r.y - r.height / 2, x0: e.clientX, y0: e.clientY, moved: false };
  $('editor').style.pointerEvents = 'none';
}
function drag(e) {
  if (dragging?.id !== e.pointerId) return;
  // A tap with a slightly unsteady finger must not move the control.
  dragging.moved ||= Math.hypot(e.clientX - dragging.x0, e.clientY - dragging.y0) > 8;
  if (!dragging.moved) return;
  const r = pad.getBoundingClientRect(), clamp = v => Math.round(Math.min(97, Math.max(3, v)) * 10) / 10;
  Object.assign(entry(dragging.ctl), {
    x: clamp((e.clientX - dragging.ox - r.x) / r.width * 100),
    y: clamp((e.clientY - dragging.oy - r.y) / r.height * 100),
  });
  $('editor').style.opacity = 0.15; // keep the panel out of the way
  apply();
}
addEventListener('pointerup', () => { $('editor').style.opacity = ''; $('editor').style.pointerEvents = ''; });
function leaveEditor() {
  editing = false; dragging = null; select(null);
  pad.classList.remove('editing'); $('editor').hidden = true;
}
$('menu').onclick = () => {
  releaseAll();
  editing = true; pad.classList.add('editing'); $('editor').hidden = false;
};
$('editor').addEventListener('pointerdown', e => e.stopPropagation());
$('editor').addEventListener('click', e => {
  const action = e.target.dataset.edit;
  if (!action) return;
  if (action === 'bigger' || action === 'smaller') {
    if (!selected) return void ($('selected').textContent = 'Tap a control first.');
    const step = action === 'bigger' ? 0.1 : -0.1;
    // 0.9 keeps every target at least about 44 px on a phone.
    entry(selected).s = Math.round(Math.min(1.6, Math.max(0.9, (entry(selected).s ?? 1) + step)) * 10) / 10;
  }
  if (action === 'opacity') settings.opacity = (settings.opacity + 1) % OPACITY.length;
  if (action === 'haptic') { settings.haptic = (settings.haptic + 1) % HAPTICS.length; click(); }
  if (action === 'rumble') settings.rumble = !settings.rumble;
  if (action === 'reset') { settings = fresh(); select(null); }
  if (action === 'done') leaveEditor();
  if (action === 'leave') { session++; invoke('disconnect'); home(); }
  apply(); save();
});

apply();
home();
