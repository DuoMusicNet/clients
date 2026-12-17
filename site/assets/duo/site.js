'use strict';
(() => {
  const menu = document.querySelector('.menu');
  if (menu) {
    menu.hidden = false;
    function open(value) {
      menu.setAttribute('aria-expanded', String(value));
      const english = document.documentElement.lang === 'en';
      menu.setAttribute('aria-label', english
        ? (value ? 'Close menu' : 'Open menu')
        : (value ? 'Cerrar menú' : 'Abrir menú'));
    }
    menu.addEventListener('click', () => open(menu.getAttribute('aria-expanded') !== 'true'));
    document.addEventListener('click', e => { if (!menu.contains(e.target)) open(false); });
    document.addEventListener('keydown', e => {
      if (e.key === 'Escape' && menu.getAttribute('aria-expanded') === 'true') {
        open(false);
        menu.focus();
      }
    });
    document.querySelector('.mast').addEventListener('focusout', e => {
      if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) open(false);
    });
  }
  const get = id => document.getElementById(id);
  const audio = get('audio');
  if (!audio) return;
  const tracks = [
    {slug:'marea', name:'Marea violeta', duration:32, levels:[34,18,12,18,14,14,25,28,15,15,14,17,24,15,23,27,13,15,19,20,20,36,23,11,22,9,22,25,23,22,16,15,16,21,17,23,32,14,13,11,23,15,11,32,16,14,23,12,18,29,24,17,17,14,17,21,14,29,24,10,12,14,17,21,33,17,11,14,6,23,20,19,22,16,8,16,19,15,21,32,12,9,7,6,5,5]},
    {slug:'luz', name:'Luz de sal', duration:30, levels:[36,19,12,26,13,15,31,28,16,16,17,14,17,16,24,30,12,13,21,19,22,36,24,11,22,8,27,28,23,22,20,16,17,18,16,25,32,16,14,15,20,15,11,32,16,15,20,13,16,30,24,18,16,14,18,25,14,28,24,10,13,15,18,21,33,19,12,14,6,15,22,18,25,16,9,15,17,16,25,34,12,13,7,10,6,5]},
    {slug:'orilla', name:'Otra orilla', duration:36, levels:[36,12,9,14,15,14,19,28,18,16,19,15,16,23,26,22,10,15,10,22,16,31,27,12,22,14,12,23,29,20,13,13,13,24,17,20,32,16,15,19,14,15,23,32,12,13,22,14,18,21,24,22,16,14,15,14,17,31,19,8,11,11,18,21,30,19,11,14,10,15,24,22,23,12,8,12,19,14,16,32,14,8,10,5,5,5]},
  ];
  const message = document.querySelector('.audio-error');
  const seek = get('seek'), button = get('toggle');
  let selected = 0, version = 0, pendingSeek = null;
  let bars = [];
  function time(n) { return Math.floor(n / 60) + ':' + String(Math.floor(n % 60)).padStart(2, '0'); }
  function draw() {
    const length = audio.duration > 0 && isFinite(audio.duration) ? audio.duration : tracks[selected].duration;
    const value = pendingSeek ?? audio.currentTime;
    seek.max = length;
    seek.value = value;
    seek.setAttribute('aria-valuetext', time(value) + ' de ' + time(length));
    get('elapsed').textContent = time(value);
    get('duration').textContent = time(Math.round(length));
    const filled = Math.round(bars.length*value/length);
    bars.forEach((rect,i) => rect.classList.toggle('heard', i < filled));
  }
  function status() {
    const playing = !audio.paused && !audio.ended;
    document.querySelector('.stage').classList.toggle('playing', playing);
    button.setAttribute('aria-label', (playing?'Pausar ':'Reproducir ') + tracks[selected].name);
    button.querySelector('use').setAttribute('href', playing?'#pause':'#play');
  }
  function load(index) {
    version++;
    audio.pause();
    pendingSeek = null;
    selected = (index + tracks.length) % tracks.length;
    const track = tracks[selected];
    get('track-title').textContent = track.name;
    audio.src = '/assets/duo/' + track.slug + '.mp3';
    bars = track.levels.map((h,i) => {
      const rect = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
      rect.setAttribute('x', i*4);
      rect.setAttribute('width', 2.5);
      rect.setAttribute('y', (40-h)/2);
      rect.setAttribute('height', h);
      rect.setAttribute('rx', 1.25);
      return rect;
    });
    get('waveform').replaceChildren(...bars);
    message.hidden = true;
    draw();
    status();
  }
  async function play() {
    const current = version;
    message.hidden = true;
    try {
      if (audio.error) audio.load();
      await audio.play();
    } catch (e) {
      if (current !== version || e.name === 'AbortError') return;
      message.textContent = 'No se pudo reproducir la muestra. Pulsa reproducir para volver a intentarlo.';
      message.hidden = false;
      status();
    }
  }
  button.addEventListener('click', () => audio.paused ? play() : audio.pause());
  function select(index) { load(index); void play(); }
  get('back').addEventListener('click', () => select(selected-1));
  get('forward').addEventListener('click', () => select(selected+1));
  seek.addEventListener('input', () => {
    const value = Number(seek.value);
    if (!audio.readyState) {
      pendingSeek = value;
      audio.preload = 'metadata';
      audio.load();
    } else {
      pendingSeek = null;
      audio.currentTime = value;
    }
    draw();
  });
  audio.addEventListener('loadedmetadata', () => {
    if (pendingSeek != null) {
      audio.currentTime = Math.min(pendingSeek,audio.duration);
      pendingSeek = null;
    }
    draw();
  });
  audio.addEventListener('timeupdate', draw);
  for (const event of ['play','pause','ended','error']) audio.addEventListener(event, status);
  audio.addEventListener('ended', () => { if (selected+1 < tracks.length) select(selected+1); else load(0); });
  window.addEventListener('pagehide', () => audio.pause());
  load(0);
  document.querySelector('.transport').hidden = false;
})();
