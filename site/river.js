// The two videos share audio focus. Never start a movie until the viewer asks.
(() => {
  const film = document.getElementById('premiere');
  const movie = document.getElementById('spot');
  const catchFish = document.getElementById('fish-movie');
  if (film.showModal) {
    for (const link of document.querySelectorAll('[data-film]')) {
      link.addEventListener('click', event => {
        if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        catchFish.pause();
        film.showModal();
        movie.play().catch(() => {});
      });
    }
    document.getElementById('close-film').onclick = () => film.close();
    film.addEventListener('click', event => {
      if (event.target !== film) return;
      const rect = film.getBoundingClientRect();
      if (event.clientX < rect.left || event.clientX > rect.right ||
          event.clientY < rect.top || event.clientY > rect.bottom) film.close();
    });
    film.addEventListener('close', () => { movie.pause(); movie.currentTime = 0; });
  }
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) { movie.pause(); catchFish.pause(); }
  });
})();

// Cropped bird layers from the 2.1.5 Mac ↔ N5105 visit test. Backgrounds, timing
// and positions adapted for two small windows. No network discovery in this page.
(() => {
  const button = document.getElementById('depart'), label = button.querySelector('span');
  const message = document.getElementById('itinerary');
  const mac = document.getElementById('departing').getContext('2d');
  const pc = document.getElementById('visiting').getContext('2d');
  const sheet = new Image();
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  const steps = ['出门了。','飞到隔壁了。','两只鸟在对唱。','该回家啦。','回来了。'];
  let timer, step = -1;
  function sprite(ctx, index, x, y, mirror = false, size = 305) {
    ctx.save();
    ctx.translate(x, y);
    if (mirror) ctx.scale(-1, 1);
    ctx.drawImage(sheet, index % 9 * 160, Math.floor(index / 9) * 160, 160, 160,
      -size/2, -size/2, size, size);
    ctx.restore();
  }
  function draw(t) {
    const part = t < 800 ? 0 : t < 2050 ? 1 : t < 3850 ? 2 : t < 5710 ? 3 : 4;
    const resident = 56 + Math.floor(t/250) % 20;
    if (part !== step && t > 0) { step = part; message.textContent = steps[part]; }
    mac.clearRect(0,0,960,468);
    pc.clearRect(0,0,960,468);
    sprite(pc, resident, 610, 250);
    if (t === 0) sprite(mac, 0, 487, 235);
    else if (t < 800) {
      const u = t/800;
      sprite(mac, 1 + Math.floor(u*8)%4, 487+620*u, 231-86*Math.sin(2.2*u));
    } else if (t < 2050) {
      const u = (t-800)/1250;
      sprite(pc, 21+Math.floor(u*14)%7, -132+478*u, 155+85*u*u, true);
    } else if (t < 3850) {
      const u = (t-2050)/1800;
      sprite(pc, 28+Math.floor(11*u), 346, 243);
      pc.fillStyle = '#105864';
      pc.font = 'bold 52px system-ui';
      pc.fillText('♪',426,128-28*Math.sin(4*Math.PI*u));
      pc.fillText('♫',505,102+20*Math.sin(4*Math.PI*u));
    } else if (t < 4750) {
      const u = (t-3850)/900;
      sprite(pc, 39+Math.floor(14*u), 346-505*u, 240-93*Math.sin(u*2.2));
    } else if (t < 5710) {
      const u = (t-4750)/960;
      sprite(mac, 5+Math.floor(10*u), 1080-593*u, 143+100*u*u);
    } else {
      sprite(mac, Math.min(20, 15+Math.floor((t-5710)/125)), 487, 243);
    }
  }
  function finish() {
    clearTimeout(timer);
    draw(6510);
    button.disabled = false;
    label.textContent = '再去一次';
  }
  function start() {
    button.disabled = true;
    step = -1;
    const began = performance.now();
    label.textContent = '串门中…';
    function tick() {
      const t = Math.max(1, performance.now()-began);
      if (t > 6500) { finish(); return; }
      if (still.matches && t >= 3800) { finish(); return; }
      draw(still.matches ? 2800 : t);
      timer = setTimeout(tick, still.matches ? 3800 : 32);
    }
    tick();
  }
  sheet.onload = () => {
    draw(0);
    button.disabled = false;
    button.onclick = start;
    document.addEventListener('visibilitychange', () => {
      if (document.hidden && button.disabled) finish();
    });
  };
  sheet.onerror = () => {
    message.textContent = '串门画面加载失败，请刷新后重试。';
    label.textContent = '未加载';
  };
  sheet.src = 'media/journey.webp';
})();

// Match the unmodified files from this release only. Send nothing to a server.
(() => {
  const files = [
    ['macOS ZIP',42009977,'ff8707b657d613403f7a65637e429903db357fadbeaa00f673fab962b2dfa758'],
    ['Windows EXE',40932514,'72350245fc418936e4b9ebac4ea0f274b55a32f41444fe3f05a4157829ec43b0'],
    ['Windows 中文 MSI',41750528,'6ef0c2f327b686598979e1eb770723d7b901a30f8c6bc6465cdb00ba0c1094cf'],
    ['Windows 英文 MSI',41754624,'1581f910d898b6eb79af585bbbef9d8dd10f9c064d181e94a4091df3f2c25141']
  ];
  const picker = document.getElementById('package');
  const status = document.getElementById('verdict');
  let check = 0;
  const say = (text, ok) => {
    status.dataset.status = ok ? 'pass' : 'fail';
    status.textContent = text;
  };
  const mismatch = '文件和 2.1.6 正式版不一致。请核对版本。若下载的就是这个版本，先不要运行，请从上方的官方链接重新下载。';
  picker.addEventListener('change', async () => {
    const current = ++check;
    const file = picker.files[0];
    if (!file) { say('', true); return; }
    if (file.name.toLowerCase().endsWith('.sig')) {
      say('这是更新签名文件。请选择同名的 EXE 或 MSI 安装包。', false); return;
    }
    if (!files.some(([,size]) => size === file.size)) { say(mismatch, false); return; }
    say('正在本机核对文件…', true);
    try {
      const bytes = await file.arrayBuffer();
      const hash = new Uint8Array(await crypto.subtle.digest('SHA-256',bytes));
      if (current !== check) return;
      const hex = Array.from(hash, b => b.toString(16).padStart(2,'0')).join('');
      const entry = files.find(([,size,digest]) => size === file.size && digest === hex);
      if (entry) say('文件与 2.1.6 正式版一致（' + entry[0] + '）。', true);
      else say(mismatch, false);
    } catch {
      if (current === check) say('这次没能读取或校验文件，请在浏览器里打开官方 HTTPS 主页再试。', false);
    }
  });
})();
