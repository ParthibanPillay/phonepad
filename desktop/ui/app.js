const $ = id => document.getElementById(id);
const network = $('network');
let chosen = null, shownQr = '', shownList = '';

async function refresh() {
  try {
    const s = await window.__TAURI__.core.invoke('status', { ip: chosen });
    const list = JSON.stringify(s.addresses);
    if (list !== shownList) {
      shownList = list;
      network.replaceChildren(...s.addresses.map(a => new Option(`${a.name}  (${a.ip})`, a.ip)));
    }
    if (s.ip) network.value = s.ip;
    if (s.qr !== shownQr) { shownQr = s.qr; $('qr').innerHTML = s.qr; }
    $('code').textContent = s.code;
    [...$('slots').children].forEach((li, i) => li.classList.toggle('on', i < s.players));
    const text = s.players ? `${s.players} of 4 controllers connected` : 'Waiting for a phone';
    if ($('players').textContent !== text) $('players').textContent = text;
    const error = s.ip ? s.error : 'No local network found. Connect this computer to Wi-Fi.';
    $('error').hidden = !error;
    if ($('error').textContent !== (error || '')) $('error').textContent = error || '';
    $('keyboard').hidden = !s.keyboard;
  } catch (e) {
    $('error').hidden = false;
    $('error').textContent = String(e);
  }
}
network.onchange = () => { chosen = network.value; refresh(); };
refresh();
setInterval(refresh, 1000);
