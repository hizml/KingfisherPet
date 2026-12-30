// Bird poses are sprite sheets from Fei. A scene owns its sounds and timeouts.
(() => {
  'use strict';
  const bird = document.querySelector('#bird');
  const ctx = bird.querySelector('canvas').getContext('2d');
  const reply = document.querySelector('#response');
  const crack = document.querySelector('#crack img');
  const repair = document.querySelector('[data-action=repair]');
  const shore = document.querySelector('.shore');
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  const sheets = {}, sounds = {};
  let state = 'idle', started = 0, last = '', hits = 0, timers = [];
  let voice, hop, tick, visible = true, nextHop = 0, petCount = 0, lastPet = 0;
  const describe = text => { reply.textContent = text; };

  function sheet(name) {
    if (!sheets[name]) {
      const img = sheets[name] = new Image();
      img.onload = refresh;
      img.src = 'media/' + (name === 'idle' ? 'plumage' : name) + '.webp';
    }
    return sheets[name];
  }
  function draw() {
    if (!visible || document.hidden) return;
    const img = sheet(state);
    if (!img.naturalWidth) return;
    const [count, fps] = clips[state];
    const elapsed = Math.max(0, performance.now() - started);
    const frame = Math.floor(elapsed * fps / 1000);
    const looping = state === 'idle' || state === 'fly';
    const idx = still.matches ? 0 : looping ? frame % count : Math.min(count - 1, frame);
    const side = img.naturalWidth / 4;
    if (last !== state + idx) {
      ctx.clearRect(0, 0, 516, 516);
      ctx.drawImage(img, (idx % 4) * side, Math.floor(idx / 4) * side, side, side, 0, 0, 516, 516);
      bird.classList.add('loaded');
      last = state + idx;
    }
    if (!still.matches && (looping || frame < count - 1)) {
      tick = setTimeout(draw, Math.max(8, (frame + 1) * 1000 / fps - elapsed));
    }
  }
  function refresh() { clearTimeout(tick); draw(); }
  function set(name) { state = name; started = performance.now(); refresh(); }
  function play(name) {
    if (voice) voice.pause();
    voice = sounds[name] ||= new Audio('media/' + name + '.wav');
    voice.volume = .58;
    voice.currentTime = 0;
    voice.play().catch(() => {});
  }
  function later(ms, fn) { timers.push(setTimeout(fn, ms)); }
  function stop() {
    timers.forEach(clearTimeout);
    timers = [];
    voice?.pause();
    hop?.cancel();
    bird.classList.remove('right');
  }
  function rest() {
    stop();
    set('idle');
    describe('摸摸我的头');
  }
  function wave(dx) {
    stop();
    nextHop = performance.now() + 3600;
    const offset = Math.sign(dx || 1) * Math.min(78, bird.offsetWidth * .23, Math.max(24, Math.abs(dx) * .48));
    bird.classList.toggle('right', offset > 0);
    set('watch');
    describe('叫我吗？');
    if (!still.matches) {
      later(240, () => {
        set('fly');
        hop = bird.animate([
          {translate:'0 0', offset:0},
          {translate:(offset * .45) + 'px -34px', offset:.13},
          {translate:offset + 'px -2px', offset:.27},
          {translate:offset + 'px -2px', offset:.73},
          {translate:(offset * .55) + 'px -18px', offset:.87},
          {translate:'0 0', offset:1}
        ], {duration:1480, easing:'linear'});
      });
    }
    later(650, () => { set('nuzzle'); describe('蹭一下。'); });
    later(1310, () => set(still.matches ? 'happy' : 'fly'));
    later(1710, rest);
  }
  function act(name) {
    stop();
    if (name === 'wave') { wave(165); return; }
    if (name === 'repair') {
      hits = 0;
      crack.style.clipPath = 'circle(0%)';
      repair.hidden = true;
      set('idle');
      describe('修好了！');
      document.querySelector('[data-action=peck]').focus({preventScroll:true});
      later(1100, rest);
      return;
    }
    if (name === 'peck') {
      set('peck');
      play('peck');
      describe('咚！');
      later(130, () => {
        hits = Math.min(6, hits + 1);
        repair.hidden = false;
        crack.style.clipPath = 'circle(' + [0,12,18,25,32,39,49][hits] + '%)';
      });
      later(300, () => { set('puff'); describe('我没使劲啊。'); });
      later(1750, rest);
      return;
    }
    if (name === 'happy') {
      const now = performance.now();
      petCount = now - lastPet < 1150 ? petCount + 1 : 1;
      lastPet = now;
      if (petCount >= 3) { name = 'puff'; petCount = 0; }
      else if (petCount === 2) name = 'nuzzle';
    }
    set(name);
    play(({happy:'peep_0', puff:'peep_0', nuzzle:'happy'})[name] || name);
    describe({eat:'再来一条？', sing:'啾——', happy:'你好呀！', nuzzle:'再摸一下。', puff:'头发乱啦！'}[name]);
    later(1000 * clips[name][0] / clips[name][1] + 130, () => set('idle'));
    later(1880, rest);
  }
  bird.addEventListener('click', () => act('happy'));
  for (const btn of document.querySelectorAll('[data-action]')) {
    btn.addEventListener('click', () => act(btn.dataset.action));
  }
  let edge, dir = 0, turns = 0, since = 0, prevTime = 0;
  function reset() { edge = undefined; dir = turns = 0; }
  shore.addEventListener('pointerleave', reset);
  shore.addEventListener('pointermove', e => {
    const now = performance.now();
    if (still.matches || e.pointerType !== 'mouse' || e.buttons || !['idle','watch'].includes(state) || now < nextHop) {
      reset(); return;
    }
    const box = bird.getBoundingClientRect();
    const dx = e.clientX - box.left - box.width/2, dy = e.clientY - box.top - box.height/2;
    if (Math.hypot(dx, dy) > box.width * 1.03) { reset(); return; }
    if (now - prevTime > 480 || now - since > 1250 || edge === undefined) {
      reset(); since = now; edge = e.clientX;
    }
    prevTime = now;
    const delta = e.clientX - edge;
    if (delta * dir > 0) edge = e.clientX;
    else if (Math.abs(delta) >= Math.max(21, box.width * .085)) {
      if (dir !== 0) turns++;
      dir = Math.sign(delta);
      edge = e.clientX;
      if (!turns) {
        stop(); bird.classList.toggle('right', dx > 0);
        set('watch'); later(1300, rest);
      }
    }
    if (turns >= 2 && now - since >= 90) { reset(); wave(dx); }
  });
  still.addEventListener('change', rest);
  document.addEventListener('visibilitychange', () => { if (document.hidden) rest(); else refresh(); });
  document.addEventListener('play', e => { if (e.target.tagName === 'VIDEO') voice?.pause(); }, true);
  if ('IntersectionObserver' in window) {
    new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting;
      if (!visible) rest(); else refresh();
    }).observe(shore);
  }
  set('idle');
  // Keep the first wave responsive, even before another control has been used.
  for (const key of ['watch','fly','nuzzle','happy']) sheet(key);
})();
