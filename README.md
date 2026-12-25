# PARADOX RALLY 88

ゲーム「PARADOX RALLY 88」の開発リポジトリです。描画には [Yoibi](https://github.com/Gazelle221B/yoibi) の土台(Rust + wgpu)を使っています。

作業の決まりは [AGENTS.md](AGENTS.md) にあります。push の前に `python tools/check_repo.py` を実行してください。

## まず走る

**W を押したまま発進し、A と D で曲がります。** 水色の車の後ろに入り、光の帯をたどってください。3台連結で OVERDRIVE に入ります。画面に「SHIFT = SMASH」と出たら、Shift でその1台を弾けます。ゲートを 88 mph 以上で通るとワープ成功です。

1レースは1970〜80年代と古代を交互に5周です。[M1 の操作と記録](docs/m1.md)を引き継ぎます。

[M2 では連結台数に合わせて歌が変わります](docs/m2.md)。試作曲は手元専用です。曲のファイルがなくても走れます。音が画面の光より遅いときは、発進前かポーズ中に K で光を遅らせます。J で早め、数字の 0 で元に戻せます。

[M3 では助手席の相棒が顔を出します](docs/m3.md)。3台で右下の LIVE に注目してください。4台でペースノートの紙が舞います。手元の掛け声は曲と別に追加できます。

[M3.5 の夜の最終直線と車の見方](docs/m35.md)では、手元の素材を読み込み、雨上がりの街を走れます。ワープ後も自車は同じ2番の車です。購入素材と録音はこのリポジトリに含めていません。素材を置かずに起動すると、試作用の車と道で遊べます。

[M4 ではワープして古代の溶岩台地へ出ます](docs/m4.md)。助手席にアイリスが乗り、ブラウザ版にはタイトルと設定の画面が付きました。これも素材は手元専用です。

[M5 では初見の5人に遊んでもらい、続けるかを決めます](docs/m5.md)。試遊は未実施です。

- Windows 版で最初の1周を試すには `cargo run --release --locked --bin pr88 -- --laps 1 --era 1980 --assist easy --first88 off` を実行します。
- 開発用の Web 版では、下の手順で起動した後、[1970〜80年代を1周](http://127.0.0.1:7388/?laps=1&era=1980&assist=easy&first88=off)、[古代を1周](http://127.0.0.1:7388/?laps=1&era=ancient&assist=easy&first88=off)、[交互に5周](http://127.0.0.1:7388/)を選べます。
- 上の1周用の起動例は、補助「やさしい」のまま初回の88アシストを切っています。1台で走った時点の測定結果は[M0 の走行試作](docs/m0.md)にあります。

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

コードと設計書を公開しています。購入素材、ゲーム画面の案、ピッチ資料、試作曲の音源と試聴ページ、生成モデルの比較資料、配布用のビルドはここには含めません。
