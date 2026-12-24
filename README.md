# PARADOX RALLY 88

ゲーム「PARADOX RALLY 88」の開発リポジトリです。描画には [Yoibi](https://github.com/Gazelle221B/yoibi) の土台(Rust + wgpu)を使っています。

作業の決まりは [AGENTS.md](AGENTS.md) にあります。push の前に `python tools/check_repo.py` を実行してください。

## まず1周走る

走行試作の M0 では、1970〜80年代と古代を1台で走れます。**W を押したまま発進し、A と D で曲がります。** 最終コーナーの先のゲートを 88 mph 以上で通るとワープ成功です。

- Windows 版で最初の1周を試すには `cargo run --release --locked --bin pr88 -- --laps 1 --era 1980 --assist easy --first88 off` を実行します。
- 開発用の Web 版では、下の手順で起動した後、[1970〜80年代を1周](http://127.0.0.1:7388/?laps=1&era=1980&assist=easy&first88=off)、[古代を1周](http://127.0.0.1:7388/?laps=1&era=ancient&assist=easy&first88=off)、[交互に5周](http://127.0.0.1:7388/)を選べます。
- 1周用の起動例は、補助「やさしい」のまま初回の88アシストを切っています。ブレーキ、復帰、パッドの操作と測定結果は[走行試作の遊び方と試験結果](docs/m0.md)にあります。

## 手元で動かす

Windows で、リポジトリの先頭から PowerShell 7 を使います。Rust は rustup で管理し、Windows 版のビルドには Visual Studio の C++ ビルドツールと Windows SDK を使います。

- Windows 版は `cargo run --release --locked --bin pr88` で開きます。既定では5周です。
- Web 版は Node.js 22 以降と、WebGPU が使える Chrome または Edge が要ります。最初に `npm ci` を実行します。次に [ビルドのスクリプト](tools/build-web.ps1)の `$toolchain` に書かれた nightly に `rust-src` と `wasm32-unknown-unknown` を入れ、[Cargo.lock](Cargo.lock) の `wasm-bindgen` と同じ版の `wasm-bindgen-cli` を用意します。

```powershell
./tools/build-web.ps1
npm run serve
```

表示された [手元のページ](http://127.0.0.1:7388/) を開きます。サーバーを止めるには PowerShell で Ctrl+C を押します。Web 版を作り直すと `dist/` の中身は入れ替わります。

`cargo test --workspace --locked` と `npm test` は画面なしで動きます。Web 版を作った後は `node tools/smoke-web.mjs` と `node tools/smoke-pages.mjs` で、手元用と配布先を想定した環境の両方を Chrome で試せます。どちらも手元で完結します。

## 設計と資料

- **[GDD(遊びの設計)](docs/GDD.md)** — まずここから
- **[TDD(技術設計書)](docs/TDD.md)** — どう作るか。作りの正
- [企画書の原文](docs/game-design-brief.md)
- [開発指針](docs/development-guidelines.md) — 素材、権利、曲の作り方
- [素材の一覧](docs/asset-list.md)と[置き場・取り出し方](docs/asset-storage.md)
- [収支とコースの計算](tools/balance/)
- [ゲーム画面の案](https://claude.ai/artifact/H8ztx24RfMsekUd3n28bvW)(非公開)
- [ピッチ資料](https://claude.ai/artifact/3KEzyZKt8WpebBHQVp5AL9)(非公開)
- [時代ごとの試作曲](https://claude.ai/artifact/SZKkN4qj91yzu7FxB4ZFht)(非公開)
- [生成モデルの比較](https://claude.ai/artifact/YUEuGUQ9uffa2iMGfSkdfn)(非公開)
