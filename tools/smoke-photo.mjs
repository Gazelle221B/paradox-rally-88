// 手元用の撮影。実際のキー、ドラッグ、ホイールで動かし、時刻が止まったままか調べる。
import assert from 'node:assert/strict';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

const [folder, songs] = process.argv.slice(2);
if (!folder || !songs) throw Error('node tools/smoke-photo.mjs <dist> <pak folder>');
const app = await serve({ folder, songs });
try {
  await smoke(app.url, async ({ open, ready, query }) => {
    for (const era of ['y1980', 'ancient']) {
      const { page } = await open(query + '&photo=60&view=front&era=' + era);
      await ready(page);
      await page.waitForFunction(() => window.observePr88().hi === true);
      const state = () => page.evaluate(() => window.observePr88());
      const first = await state();
      assert.equal(first.era, era);
      assert.equal(first.night, era === 'y1980');
      assert.equal(first.carTriangles, 107872);
      assert.deepEqual(first.photoCamera, { view: 'Front', offset: [0, 0, 0] });
      const box = await page.locator('#game').boundingBox();
      const x = box.x + 0.65 * box.width, y = box.y + 0.5 * box.height;
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x - 240, y + 50, { steps: 4 });
      await page.mouse.up();
      await page.mouse.wheel(0, -350);
      await page.waitForFunction(() => window.observePr88().photoCamera.offset[2] > 0);
      assert.ok((await state()).photoCamera.offset.every(n => n > 0));
      for (const [key, view] of [['3', 'Side'], ['1', 'Drive'], ['2', 'Front']]) {
        await page.keyboard.press(key);
        assert.deepEqual((await state()).photoCamera, { view, offset: [0, 0, 0] });
      }
      await page.keyboard.down('ArrowLeft');
      await page.waitForFunction(() => window.observePr88().photoCamera.offset[0] < -0.1);
      await page.keyboard.up('ArrowLeft');
      await page.keyboard.press('r');
      await page.mouse.click(x, y);
      await page.keyboard.press('Enter');
      const final = await state();
      assert.deepEqual(final.photoCamera, first.photoCamera);
      for (const key of ['era', 'dist', 'clockMillis', 'phase', 'ticks', 'carTriangles', 'heard']) {
        assert.equal(final[key], first[key], key);
      }
      assert.ok(final.frame > first.frame);
      console.log(era, final.carTriangles, final.phase, 'drag, wheel, presets, turn and reset OK');
      await page.close();
    }
  });
} finally {
  await app.close();
}
