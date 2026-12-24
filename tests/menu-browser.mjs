// Isolated W-14 DOM check. Uses no game, model or audio assets.
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { chromium } from 'playwright-core';
import assert from 'node:assert/strict';
const sources = {
  '/menu.js': await readFile(new URL('../web/menu.js', import.meta.url)),
  '/menu.css': await readFile(new URL('../web/menu.css', import.meta.url))
};
const text = JSON.parse(await readFile(new URL('../data/text/ja.json', import.meta.url)));
const credits = JSON.parse(await readFile(new URL('../data/credits.json', import.meta.url), 'utf8'));
const html = '<!doctype html><html lang="ja"><meta charset="utf-8"><link rel="stylesheet" href="/menu.css"><body><script type="module">import {mountMenu} from "/menu.js";window.actions=[];window.menu=mountMenu({credits:' + JSON.stringify(credits) + ',text:' + JSON.stringify(text) + ',action:(...args)=>actions.push(args)});menu.update({phase:"ready"});</script></body></html>';
const server = createServer((req,res) => { const body = req.url === '/' ? html : sources[req.url]; res.writeHead(body ? 200 : 404, {'Content-Type':req.url.endsWith('.js') ? 'text/javascript' : req.url.endsWith('.css') ? 'text/css' : 'text/html'});res.end(body); });
await new Promise(resolve => server.listen(0,'127.0.0.1',resolve));
const browser = await chromium.launch({channel:'chrome',args:['--no-proxy-server']});
try {
  const page=await browser.newPage({viewport:{width:1280,height:720}});
  const errors=[];page.on('pageerror',e=>errors.push(e.message));
  await page.goto('http://127.0.0.1:'+server.address().port);
  await page.waitForFunction(()=>window.menu?.active);
  assert.equal(await page.locator(':focus').textContent(),'スタート');
  await page.keyboard.press('Enter');
  assert.deepEqual(await page.evaluate(()=>actions.pop()),['begin',undefined]);
  await page.getByRole('button',{name:'設定',exact:true}).click();
  await page.keyboard.press('ArrowRight');
  assert.deepEqual(await page.evaluate(()=>actions.pop()),['setting',{key:'gentle',value:false}]);
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowRight');
  assert.deepEqual(await page.evaluate(()=>actions.pop()),['setting',{key:'assist',value:'normal'}]);
  await page.keyboard.press('ArrowRight');
  assert.deepEqual(await page.evaluate(()=>actions.pop()),['setting',{key:'assist',value:'off'}]);
  await page.keyboard.press('Escape');
  assert.equal(await page.locator('#race-menu').getAttribute('data-sheet'),'');
  await page.evaluate(()=>menu.update({phase:'running'}));
  assert.equal(await page.evaluate(()=>menu.active),false);
  await page.evaluate(()=>menu.update({phase:'paused'}));
  await page.keyboard.press('Escape');
  assert.deepEqual(await page.evaluate(()=>actions.pop()),['resume',undefined]);
  await page.evaluate(()=>menu.update({phase:'finished',clockMillis:314764,warped:31,laps:5,assist:'off'}));
  assert.equal(await page.locator('.menu-time').textContent(),'5:14.764');
  assert.equal(await page.locator('.menu-stats dd').first().textContent(),'5 / 5');
  await page.keyboard.press('KeyR');
  assert.deepEqual(await page.evaluate(()=>actions.pop()),['retry',undefined]);
  await page.getByRole('button',{name:'クレジット',exact:true}).click();
  if (process.env.PR88_EVIDENCE) await page.screenshot({ path: process.env.PR88_EVIDENCE + '/credits.png' });
  assert.equal(await page.locator('.menu-credits dd').first().textContent(),'Fan creation of Ailis by IZUMO.com');
  await page.evaluate(()=>menu.poll({buttons:Array(16).fill(0)}));
  await page.evaluate(()=>menu.poll({buttons:[0,1]}));
  assert.equal(await page.locator('#race-menu').getAttribute('data-sheet'),'');
  for (const [width,height] of [[1920,1080],[1280,720],[390,844],[320,568]]) {
    await page.setViewportSize({width,height});
    const box=await page.locator('.menu-panel').boundingBox();
    assert(box.x>=0&&box.y>=0&&box.x+box.width<=width&&box.y+box.height<=height);
  }
  await page.evaluate(()=>{menu.update({phase:'paused'});menu.update({phase:'ready'});});
  assert.equal(await page.evaluate(()=>document.activeElement.textContent),'スタート');
  assert.deepEqual(errors,[]);
  console.log('W-14 isolated Chrome DOM passed, keyboard, pad, settings, results, 4 sizes');
} finally { await browser.close(); await new Promise(resolve=>server.close(resolve)); }
