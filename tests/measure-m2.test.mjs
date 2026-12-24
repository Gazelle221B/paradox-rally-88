import test from 'node:test';
import assert from 'node:assert/strict';
import { audibleTime, analyzeM2, parseArgs } from '../tools/measure-m2.mjs';

function report() {
  return { v:1, seconds:600, rate:48000, gaps:0,
    beats:Array.from({length:1200}, (_,i) => ({device:1,generation:1,frame:i*24000,
      elapsed:i/2,presentedAt:i*500+8,audibleAt:i*500})),
    links:['increase','decrease'].map((kind,id) => ({id,kind,commandFrame:100,responseFrame:200,
      rate:48000,limitFrames:24000,requestAt:100,audibleAt:152.08333333333334,heardAt:160.08333333333334})),
    producer:{normal:{frames:480000,computeMs:200,maxChunkMs:1},lab:{frames:48000,computeMs:100,maxChunkMs:2}} };
}
test('audio callback frame maps to output timestamp without adding delay twice', () => {
  const t={taken:48000,contextFrame:96000,contextTime:1.9,performanceTime:1000,rate:48000};
  assert.ok(Math.abs(audibleTime(48000,t)-1100)<1e-9);
  assert.ok(Math.abs(audibleTime(72000,t)-1600)<1e-9);
  assert.equal(audibleTime(0,{...t,contextTime:0}),null);
  assert.equal(audibleTime(0,null),null);
});
test('complete ten-minute evidence passes and retains signed minute medians', () => {
  const s=analyzeM2(report());
  assert.equal(s.L1.passed,true); assert.equal(s.L2.passed,true);assert.equal(s.L4.passed,true);
  assert.equal(s.L2.minutes.length,10);assert.equal(s.L2.minutes[9].median,8);
  assert.ok(Math.abs(s.L1.reportedDeviceDelayMs.median-50)<1e-8);
});
test('duplicates cannot inflate beat coverage; generations have distinct identities', () => {
  const r=report(); r.beats.push(...r.beats);
  assert.equal(analyzeM2(r).L2.beats,1200);
  r.beats.push({...r.beats[0],generation:2});
  assert.equal(analyzeM2(r).L2.beats,1201);
});
test('more than one percent exclusions fail; missing clock is an exclusion', () => {
  const r=report();for(let i=0;i<13;i++) r.beats[i].exclude='gap';
  assert.equal(analyzeM2(r).L2.passed,false);
  r.beats[14].audibleAt=null;
  assert.equal(analyzeM2(r).L2.exclusions['missing-clock'],1);
});
test('95 percent of included beats must fit the inclusive frame boundary', () => {
  const r=report(); for(let i=0;i<60;i++)r.beats[i].presentedAt=r.beats[i].audibleAt+20;
  assert.equal(analyzeM2(r).L2.passed,true);
  r.beats[60].presentedAt=r.beats[60].audibleAt+20;
  assert.equal(analyzeM2(r).L2.passed,false);
});
test('unknown times cannot turn a borderline run into a pass', () => {
  const r=report();
  for (let i=0;i<60;i++) r.beats[i].presentedAt=r.beats[i].audibleAt+20;
  r.beats[0].audibleAt=null;
  const atLimit=analyzeM2(r).L2;
  assert.equal(atLimit.eligible,1200);
  assert.equal(atLimit.within,1140);
  assert.equal(atLimit.confirmedFraction,.95);
  assert.equal(atLimit.passed,true);
  r.beats[60].exclude='stale-clock';
  const below=analyzeM2(r).L2;
  assert.ok(below.withinFrameFraction>.95);
  assert.equal(below.passed,false);
  r.beats[0].exclude='pause';
  r.beats[60].exclude='gap';
  r.beats[61].exclude='device';
  const interrupted=analyzeM2(r).L2;
  assert.equal(interrupted.eligible,1197);
  assert.equal(interrupted.within,1138);
  assert.equal(interrupted.passed,true);
});
test('short, empty, sparse and gapped-in-time runs cannot pass ten-minute criterion', () => {
  const r=report();r.seconds=10;assert.equal(analyzeM2(r).L2.passed,null);
  r.seconds=600;r.beats=[];assert.equal(analyzeM2(r).L2.passed,null);
  r.beats=report().beats.filter(b=>b.elapsed<540);assert.equal(analyzeM2(r).L2.passed,null);
});
test('missing and falsely cancelled responses fail, out-of-bound changes fail', () => {
  const r=report();delete r.links[0].responseFrame;assert.equal(analyzeM2(r).L1.passed,false);
  r.links[0].cancelled=true;assert.equal(analyzeM2(r).L1.cancelled,0);
  assert.equal(analyzeM2(r).L1.invalidCancellationFlags,1);
  r.links[1].responseFrame=99999;assert.equal(analyzeM2(r).L1.passed,false);
});

test('only a contiguous return within the same closed grid is excluded', () => {
  const r=report();
  const row={cancelled:true,generation:1,device:1,closedAt:1000,rate:48000,limitFrames:24000,kind:'increase'};
  r.links.push({...row,id:3,commandFrame:500,from:2,to:3}, {...row,id:4,commandFrame:600,from:3,to:2});
  assert.equal(analyzeM2(r).L1.cancelled,2);
  assert.equal(analyzeM2(r).L1.passed,true);
  r.links[3].closedAt=2000;
  assert.equal(analyzeM2(r).L1.cancelled,0);
  assert.equal(analyzeM2(r).L1.passed,false);
  r.links[3].closedAt=1000;r.links[3].from=4;
  assert.equal(analyzeM2(r).L1.cancelled,0);
});

test('interrupted generation is separately counted, missing command acknowledgements stay incomplete', () => {
  const r=report();
  r.links.push({id:3,interrupted:true,commandFrame:50,responseFrame:null});
  assert.equal(analyzeM2(r).L1.interrupted,1);
  assert.equal(analyzeM2(r).L1.passed,true);
  r.links.push({id:4,commandFrame:null,responseFrame:null,closedAt:1000,kind:'increase'});
  assert.equal(analyzeM2(r).L1.incomplete.length,1);
  assert.equal(analyzeM2(r).L1.passed,false);
});

test('device estimate and nearest-picture timestamps are separate distributions', () => {
  const r=report();const l=analyzeM2(r).L1;
  assert.ok(Math.abs(l.reportedDeviceDelayMs.median-50)<1e-8);
  assert.ok(Math.abs(l.nearestPictureDelayMs.median-58)<1e-8);
  assert.equal(l.pictureMinusAudioMs.median,8);
  assert.equal(l.withinDeviceTarget,true);
  r.links.forEach(e=>delete e.audibleAt);
  assert.equal(analyzeM2(r).L1.reportedDeviceDelayMs.n,0);
  assert.equal(analyzeM2(r).L1.missingDeviceTimes,2);
  assert.equal(analyzeM2(r).L1.withinDeviceTarget,null);
});

test('meeting the beat deadline does not certify the output device', () => {
  const r=report();
  r.links[1].audibleAt += 150;
  const l=analyzeM2(r).L1;
  assert.equal(l.passed,true);
  assert.equal(l.withinDeviceTarget,false);
  assert.equal(l.overTarget,1);
  delete r.links[0].audibleAt;
  assert.equal(analyzeM2(r).L1.withinDeviceTarget,false);
  r.links[1].audibleAt -= 150;
  assert.equal(analyzeM2(r).L1.withinDeviceTarget,null);
});

test('a tiny final partial minute and ordinary countdown restarts preserve ten-minute coverage', () => {
  const r=report();r.seconds=600.016;
  r.beats=r.beats.filter(b=>b.elapsed<300||b.elapsed>=302);
  assert.equal(analyzeM2(r).L2.passed,true);
  r.beats=r.beats.filter(b=>b.elapsed<300||b.elapsed>=310);
  assert.equal(analyzeM2(r).L2.passed,null);
});
test('lab must actually run and meet CPU budget, slow underruns request fallback', () => {
  const r=report();r.producer.lab.frames=0;assert.equal(analyzeM2(r).L4.passed,null);
  r.producer.lab.frames=48000;r.producer.lab.computeMs=251;assert.equal(analyzeM2(r).L4.passed,false);
  r.slow=true;r.gaps=1;assert.equal(analyzeM2(r).L4.fallbackRequired,true);
  delete r.producer;assert.equal(analyzeM2(r).L4.passed,null);
});
test('CLI validates time and required destination', () => {
  assert.deepEqual(parseArgs(['dist','--output','a.json','--seconds','5','--slow']),{folder:'dist',output:'a.json',seconds:5,slow:true});
  assert.equal(parseArgs(['dist','--output','a.json','--songs','local']).songs, 'local');
  assert.throws(() => parseArgs(['dist','--output','a.json','--songs']));
  for(const args of [[],['dist','--output','x','--seconds','NaN'],['dist','--output','x','--other']])assert.throws(()=>parseArgs(args));
});
