import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseArgs, validateExit } from '../tools/smoke-warp.mjs';

test('warp CLI accepts full and quick local trials and offline five laps', () => {
  const args=['--assets','local/M4/assets','--output','local/report.json'];
  assert.equal(parseArgs(args).trials,20);
  assert.equal(parseArgs([...args,'--trials','2']).trials,2);
  const five=parseArgs([...args,'--five','--offline']);
  assert.equal(five.five,true);assert.equal(five.offline,true);
  assert.equal(parseArgs(['--url','http://127.0.0.1:7394/','--output','x']).url,'http://127.0.0.1:7394/');
  for (const tail of [['--trials','0'],['--trials','101'],['--trials','NaN'],['--offline'],['--bad'],['--url','https://example.com/']])
    assert.throws(()=>parseArgs([...args,...tail]));
});
test('L3 uses raw signed device delta without rounding and rejects gaps and fallback', () => {
  const row={frame:10000,heard:10480,rate:48000,deltaMs:10,generation:2,deviceGeneration:3,gaps:0,success:true,fallback:false};
  assert.equal(validateExit(row,true),row);
  validateExit({...row,heard:9520,deltaMs:-10},true);
  for (const change of [{heard:10802,deltaMs:802/48},{heard:9198,deltaMs:-802/48},
    {fallback:true},{gaps:1},{success:false},{rate:0},{deltaMs:9.9},{deviceGeneration:0},{deltaMs:NaN}])
    assert.throws(()=>validateExit({...row,...change},true));
});
