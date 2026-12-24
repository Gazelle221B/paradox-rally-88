// 配布版を確かめるためのサーバー。 npm run serve:pages -- <フォルダ>
// GitHub Pages と同じく、サブパスに置き、分離の見出しも CSP も付けない。
import { realpathSync } from 'node:fs';
import { serve } from './serve.mjs';

export const servePages = options =>
  serve({ ...options, path: '/paradox-rally-88/', headers: { 'Cache-Control': 'max-age=600' } });

// リンクをたどった先のフォルダで動かしても合うように、実際のパスで比べる。
if (import.meta.filename === realpathSync(process.argv[1])) {
  console.log((await servePages({ folder: process.argv[2], port: 7389 })).url);
}
