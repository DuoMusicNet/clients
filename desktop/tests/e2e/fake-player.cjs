#!/usr/bin/env node
// Reproductor simulado para probar Connect sin un móvil: habla el protocolo real contra
// un servidor real. Uso (requiere el paquete `ws`, p. ej. con NODE_PATH):
//   fake-player.cjs <origen> <usuario> <contraseña> [--basic] [--no-ack=accion]
// Con --basic solo anuncia `playQueue`, como las apps antiguas.
const WebSocket = require('ws');
const [origin, username, password, ...flags] = process.argv.slice(2);
const basic = flags.includes('--basic');
const noAck = (flags.find(f => f.startsWith('--no-ack=')) || '').split('=')[1];
let queue = [], index = 0, position = 0, playing = false, shuffle = false, repeat = 'off', volume = 0.7, muted = false;
let revision = 'rev-0', revCount = 0, last = Date.now(), ws;
const bump = () => { revision = `rev-${++revCount}`; };
const tick = () => { const now = Date.now(); if (playing) position += (now - last) / 1000; last = now; };
function publish(full) {
  tick();
  const track = queue[index];
  if (!track) return ws.send(JSON.stringify({ type: 'state', state: null }));
  const state = { track, position, duration: track.duration || 180, playing, buffering: false, canNext: index + 1 < queue.length };
  if (!basic) Object.assign(state, { queueRevision: revision, queueIndex: index, shuffle, repeat, volume, muted });
  if (!basic && full) state.queue = queue;
  ws.send(JSON.stringify({ type: 'state', state }));
}
function apply(m) {
  tick();
  switch (m.action) {
    case 'play': playing = true; break;
    case 'pause': playing = false; break;
    case 'next': if (index + 1 >= queue.length) return false; index++; position = 0; bump(); break;
    case 'previous': if (index > 0) index--; position = 0; bump(); break;
    case 'seek': position = m.position; break;
    case 'playQueue': queue = m.queue; index = m.index; position = 0; playing = true; shuffle = !!m.shuffle; bump(); break;
    case 'transfer': playing = false; break;
    case 'queueEdit':
      switch (m.operation) {
        case 'append': queue = [...queue, m.track]; break;
        case 'next': queue = [...queue.slice(0, index + 1), m.track, ...queue.slice(index + 1)]; break;
        case 'remove': queue = queue.filter((_, i) => i !== m.from); break;
        case 'move': { const q = [...queue]; const [t] = q.splice(m.from, 1); q.splice(m.to, 0, t); queue = q; break; }
        case 'clear': queue = queue.slice(0, index + 1); break;
        case 'jump': index = m.from; position = 0; break;
        case 'shuffle': shuffle = m.value; break;
        case 'repeat': repeat = m.value; break;
        case 'volume': volume = m.value; break;
        case 'mute': muted = m.value; break;
        default: return false;
      }
      bump();
      break;
    default: return false;
  }
  return true;
}
(async () => {
  const login = await fetch(`${origin}/api/v1/auth/login`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username, password, transport: 'bearer' }) });
  const { session } = await login.json();
  // Sin canción no aparecería en la lista: empieza con un álbum cargado y en pausa.
  const lib = await (await fetch(`${origin}/api/v1/catalog/tracks?limit=500`, { headers: { Authorization: `Bearer ${session.token}` } })).json();
  queue = lib.items.filter(t => t.album === 'Mareas').map(({ id, title, artist, artistId, album, albumId, coverUrl, duration }) => ({ id, title, artist, artistId, album, albumId, coverUrl, duration }));
  ws = new WebSocket(`${origin.replace(/^http/, 'ws')}/api/v1/connect`, { headers: { Authorization: `Bearer ${session.token}` } });
  ws.on('open', () => ws.send(JSON.stringify({ type: 'hello', version: 1, role: 'player', platform: 'android', deviceKey: 'fake-player-e2e', name: 'Móvil de prueba', capabilities: basic ? ['playQueue'] : ['playQueue', 'queueControl'] })));
  ws.on('message', raw => {
    const m = JSON.parse(raw);
    if (m.type === 'ready') { publish(true); setInterval(() => publish(false), 2000); console.log('ready'); }
    if (m.type === 'command') {
      console.log(JSON.stringify({ action: m.action, operation: m.operation, value: m.value, position: m.position, from: m.from, to: m.to, n: m.queue && m.queue.length }));
      if (m.action === noAck) return;
      const before = revision;
      const ok = m.expiresAt ? Date.now() <= m.expiresAt && apply(m) : apply(m);
      publish(revision !== before);
      const ack = { type: 'ack', id: m.id, ok };
      if (m.action === 'transfer') ack.snapshot = { queue, index, position, repeat };
      ws.send(JSON.stringify(ack));
    }
  });
  ws.on('close', c => { console.log('closed', c); process.exit(0); });
})();
