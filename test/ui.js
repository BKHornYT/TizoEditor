const { chromium } = require('playwright-core');
const { spawn } = require('child_process');
const fs = require('fs');
const dir = __dirname, exe = 'D:/tizo-editor/build/release/tizo-editor.exe';
const sleep = ms => new Promise(r => setTimeout(r, ms));
(async () => {
  const addr = dir + '/addr.txt'; try { fs.unlinkSync(addr); } catch {}
  for (const f of fs.readdirSync(dir)) if (/\((clip|edited|small|frame)/.test(f)) fs.unlinkSync(dir + '/' + f);
  const srv = spawn(exe, ['--serve', addr, dir + '/clip.mp4'], { windowsHide: true, env: { ...process.env, TIZOEDITOR_FFMPEG: 'D:/gif-studio/tools/ffmpeg.exe', TIZOEDITOR_CLASSES: 'Software\\TizoEditorUiTest' } });
  const errors = [];
  let browser;
  try {
    for (let i = 0; i < 50 && !fs.existsSync(addr); i++) await sleep(100);
    browser = await chromium.launch({ channel: 'msedge', headless: true });
    const page = await browser.newPage({ viewport: { width: 1200, height: 770 } });
    page.on('pageerror', e => errors.push(e.message));
    page.on('console', m => { if (m.type() === 'error') errors.push(m.text()); });
    const url = fs.readFileSync(addr, 'utf8');
    const t0 = Date.now();
    await page.goto(url);
    await page.waitForFunction(() => document.querySelector('#video').readyState >= 2, null, { timeout: 15000 });
    console.log('video shown after ms', Date.now() - t0);
    await sleep(800);
    await page.screenshot({ path: dir + '/1-video.png' });
    const clock = () => page.textContent('#clock');
    // cut: keep 2-6 and 10-14
    const at = async t => page.evaluate(t => seek(t), t);
    await at(2); await page.keyboard.press('i'); await at(14); await page.keyboard.press('o');
    await at(6); await page.keyboard.press('s'); await at(10); await page.keyboard.press('s');
    await page.evaluate(() => { S.sel = 1; }); await page.keyboard.press('Delete');
    console.log('after cutting:', await clock(), JSON.stringify(await page.evaluate(() => S.segs)));
    await page.keyboard.press('Control+z'); console.log('undo gives parts', await page.evaluate(() => S.segs.length));
    await page.evaluate(() => { S.sel = 1; }); await page.keyboard.press('Delete');
    // playing skips the removed part
    await at(5.6); await page.keyboard.press(' '); await sleep(1200);
    console.log('play over the gap lands at', await page.evaluate(() => video.currentTime.toFixed(2)));
    await page.keyboard.press(' ');
    // drag the last handle
    const g = await page.locator('.grip.b').last().boundingBox(), l = await page.locator('#line').boundingBox();
    await page.mouse.move(g.x + 5, g.y + 30); await page.mouse.down(); await page.mouse.move(l.x + l.width * 0.65, g.y + 30, { steps: 5 }); await page.mouse.up();
    console.log('dragged end to', await page.evaluate(() => S.segs.at(-1).b.toFixed(2)));
    const saveAndWait = async label => {
      const t = Date.now(); if (await page.isHidden('#savebox')) await page.click('#save'); await page.screenshot({ path: dir + '/2-savebox-' + label.split(' ')[0] + '.png' }); await page.click('#dosave');
      await page.waitForFunction(() => !document.querySelector('#done').hidden || !document.querySelector('#failed').hidden, null, { timeout: 60000 });
      const text = await page.evaluate(() => document.querySelector('#failed').hidden ? document.querySelector('#dtext').textContent : 'FAILED ' + document.querySelector('#ftext').textContent);
      console.log(label, Date.now() - t, 'ms |', text.replace(/\n/g, ' | '));
    };
    console.log('mode', await page.evaluate(() => S.mode));
    await saveAndWait('instant save'); await page.screenshot({ path: dir + '/2-saved.png' }); await page.keyboard.press('Escape');
    // crop 9:16, rotate, save exact
    await page.click('#ratios [data-r="0.5625"]');
    console.log('crop px', await page.evaluate(() => cropPixels()), 'mode', await page.evaluate(() => S.mode));
    const h = await page.locator('#crop i[data-h=se]').boundingBox();
    await page.mouse.move(h.x + 6, h.y + 6); await page.mouse.down(); await page.mouse.move(h.x - 40, h.y - 60, { steps: 4 }); await page.mouse.up();
    const p = await page.evaluate(() => cropPixels()); console.log('crop resized', p, 'ratio', (p[2] / p[3]).toFixed(3));
    await page.screenshot({ path: dir + '/3-crop.png' });
    await saveAndWait('cropped save'); await page.keyboard.press('Escape');
    await page.click('#rr'); await page.click('#fh'); await sleep(200); await page.screenshot({ path: dir + '/4-turned.png' });
    await page.click('#save'); await page.click('#modes [data-m=size]'); await page.click('#sizes [data-mb="10"]');
    await saveAndWait('fit size save'); await page.keyboard.press('Escape');
    await page.click('#shot'); await page.waitForSelector('#done:not([hidden])'); console.log('frame |', (await page.textContent('#dtext')).replace(/\n/g, ' | ')); await page.keyboard.press('Escape');
    // a format the browser cannot play
    await page.evaluate(d => api('open', { path: d + '/old.avi' }).then(show), dir);
    await page.waitForFunction(() => document.querySelector('#video').readyState >= 2, null, { timeout: 30000 });
    console.log('avi preview plays, duration', await page.evaluate(() => video.duration.toFixed(2)));
    // picture
    await page.evaluate(d => api('open', { path: d + '/pic.png' }).then(show), dir);
    await page.waitForFunction(() => P && P.ready);
    await sleep(200);
    const c = await page.locator('#canvas').boundingBox();
    const drag = async (x1, y1, x2, y2) => { await page.mouse.move(c.x + c.width * x1, c.y + c.height * y1); await page.mouse.down(); await page.mouse.move(c.x + c.width * x2, c.y + c.height * y2, { steps: 4 }); await page.mouse.up(); };
    await page.click('[data-go=draw]'); await page.click('[data-pen=box]'); await drag(.1, .1, .4, .4);
    await page.click('[data-pen=arrow]'); await drag(.8, .8, .5, .5);
    await page.click('[data-pen=blur]'); await drag(.55, .08, .95, .35);
    await page.click('[data-pen=text]'); await page.mouse.click(c.x + c.width * .12, c.y + c.height * .7); await page.keyboard.type('Tizo æøå'); await page.keyboard.press('Enter');
    console.log('picture steps', await page.evaluate(() => P.back.length));
    await sleep(200); await page.screenshot({ path: dir + '/5-picture.png' });
    await page.click('[data-go=crop]'); await page.click('#rr'); console.log('turned', await page.evaluate(() => [P.c.width, P.c.height]));
    await page.keyboard.press('Control+z'); console.log('undone', await page.evaluate(() => [P.c.width, P.c.height]));
    await page.click('[data-go=crop]'); await page.click('#ratios [data-r="1"]'); await page.keyboard.press('Enter'); console.log('square crop', await page.evaluate(() => [P.c.width, P.c.height]));
    await page.click('[data-go=size]'); await page.fill('#pw', '300'); await page.click('#resize'); console.log('resized', await page.evaluate(() => [P.c.width, P.c.height]));
    await page.click('#save'); await page.click('#formats [data-f=jpg]'); await saveAndWait('jpg save'); await page.keyboard.press('Escape');
    await page.click('#gear'); await sleep(150); await page.screenshot({ path: dir + '/6-settings.png' });
    await page.click('#inmenu'); await sleep(300); console.log('menu on', await page.evaluate(() => about.menu));
    await page.click('#inmenu'); await sleep(300); console.log('menu off', !(await page.evaluate(() => about.menu)));
    // small window
    await page.keyboard.press('Escape'); await page.setViewportSize({ width: 860, height: 560 });
    await page.evaluate(d => api('open', { path: d + '/clip.mp4' }).then(show), dir); await sleep(1200);
    await page.screenshot({ path: dir + '/7-small.png' });
    await page.click('[data-go=speed]'); await page.click('#speeds [data-v="2"]'); await page.click('[data-go=sound]'); await page.click('#mute'); console.log('speed/sound', await page.evaluate(() => [S.speed, S.mute])); await page.screenshot({ path: dir + '/8-sound.png' });
    await page.emulateMedia({ colorScheme: 'dark' }); await page.setViewportSize({ width: 1200, height: 770 }); await page.click('[data-go=crop]'); await sleep(600); await page.screenshot({ path: dir + '/9-dark.png' });
    const empty = await browser.newPage({ viewport: { width: 1200, height: 770 } });
    await empty.goto(url); await sleep(600); await empty.screenshot({ path: dir + '/0-empty.png' });
  } catch (e) { console.log('TEST STOPPED', e.message); }
  console.log('page errors:', errors);
  if (browser) await browser.close();
  srv.kill();
})();
