// W-12/W-14. Real game, DOM and standard mapped pad. No images or audio capture.
import assert from 'node:assert/strict';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';
const args=process.argv.slice(2),option=k=>{const i=args.indexOf(k);return i<0?undefined:args[i+1]};
const sound=args.includes('--sound');
const app=await serve({folder:option('--dist'),songs:option('--assets')});
try {
 await smoke(app.url,async({open,ready,query})=>{
  const reports=[];
  async function boot(extra=''){
   const {page}=await open(query+'&menu=1'+(sound?'':'&mute')+extra);
   await ready(page);await page.locator('#race-menu').waitFor({state:'visible'});
   await page.waitForFunction(()=>window.observePr88().frame>120);
   const reads=[];page.on('request',r=>{if(!r.url().startsWith('blob:'))reads.push(r.url())});
   return {page,reads};
  }
  async function state(page,phase){await page.waitForFunction(p=>window.observePr88().phase===p,phase,{timeout:15000})}
  async function bounded(page,work,limit){const before=await page.evaluate(()=>performance.now());await work();await state(page,'countdown');const ms=await page.evaluate(t=>performance.now()-t,before);assert(ms<=limit,`retry ${ms} > ${limit}`);return ms}
  async function noReads(reads){assert.deepEqual(reads,[],'retry requested new data')}
  {
   const {page,reads}=await boot();
   await page.keyboard.press('ArrowDown');await page.keyboard.press('Enter');
   assert.equal(await page.locator('#race-menu').getAttribute('data-sheet'),'settings');
   await page.keyboard.press('ArrowLeft'); // gentle -> true
   const gentle=await page.locator('[data-setting="gentle"]').inputValue();
   await page.keyboard.press('Escape');await page.keyboard.press('KeyW');await state(page,'countdown');
   await state(page,'running');if(sound){await page.waitForLoadState('networkidle');assert.equal(await page.evaluate(()=>window.observePr88().audioState),'running');reads.length=0;}await page.keyboard.press('Escape');await state(page,'paused');
   const retry=await bounded(page,()=>page.keyboard.press('KeyR'),1500);
   await state(page,'running');await page.keyboard.press('Escape');await state(page,'paused');await page.keyboard.press('KeyQ');await state(page,'ready');
   await page.keyboard.press('ArrowDown');await page.keyboard.press('Enter');assert.equal(await page.locator('[data-setting="gentle"]').inputValue(),gentle);
   await noReads(reads);reports.push({mode:'keyboard',pauseRetryMs:retry,settings:true});await page.close();
  }
  {
   if(sound) console.log('Pad test uses mute because a synthetic Gamepad does not grant browser audio activation.');
   const {page,reads}=await boot('&mute');
   await page.evaluate(()=>{window.menuTestButtons=Array(16).fill(0);navigator.getGamepads=()=>[{connected:true,mapping:'standard',axes:[0,0],buttons:menuTestButtons.map(value=>({value,pressed:value>.5}))}]});
   async function press(i){const frame=await page.evaluate(i=>{menuTestButtons[i]=1;return window.observePr88().frame},i);await page.waitForFunction(f=>window.observePr88().frame>f+3,frame);const up=await page.evaluate(i=>{menuTestButtons[i]=0;return window.observePr88().frame},i);await page.waitForFunction(f=>window.observePr88().frame>f+2,up)}
   await press(13);await press(0);assert.equal(await page.locator('#race-menu').getAttribute('data-sheet'),'settings');await press(14);const gentle=await page.locator('[data-setting="gentle"]').inputValue();await press(1);await press(0);await state(page,'running');
   await press(9);await state(page,'paused');
   await press(13);await press(13);const retry=await bounded(page,()=>press(0),1500);await state(page,'running');await press(9);await state(page,'paused');await press(13);await press(13);await press(13);await press(0);await state(page,'ready');
   await press(13);await press(0);assert.equal(await page.locator('[data-setting="gentle"]').inputValue(),gentle);await noReads(reads);reports.push({mode:'standard-pad',pauseRetryMs:retry,settings:true,audio:'muted synthetic pad'});await page.close();
  }
  {
   const {page,reads}=await boot('&scene=gate-40&era=ancient&laps=1&first88=off');
   await page.keyboard.press('Enter');await state(page,'running');if(sound){await page.waitForLoadState('networkidle');assert.equal(await page.evaluate(()=>window.observePr88().audioState),'running');reads.length=0;}await page.keyboard.press('Escape');await state(page,'paused');const pauseRetry=await bounded(page,()=>page.keyboard.press('KeyR'),1500);await state(page,'finished');
   const finished=await page.evaluate(()=>performance.now());
   assert.equal(await page.locator('#race-menu').isVisible(),false,'result obscures FINAL WARP');
   await page.locator('#race-menu[data-phase="finished"]').waitFor({state:'visible',timeout:5000});
   const finalDisplayMs=await page.evaluate(t=>performance.now()-t,finished);assert(finalDisplayMs>=1850,'FINAL WARP too short');
   const result=await page.locator('.menu-time').textContent();const retry=await bounded(page,()=>page.keyboard.press('Enter'),3000);assert.equal(await page.evaluate(()=>window.observePr88().era),'ancient');await noReads(reads);
   reports.push({mode:'ancient-result',pauseRetryMs:pauseRetry,resultRetryMs:retry,finalDisplayMs,result});await page.close();
  }
  console.log('W-12/W-14',JSON.stringify(reports));
 });
}finally{await app.close()}
