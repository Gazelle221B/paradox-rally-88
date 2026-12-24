# コースの見本と手元の素材を作る

## 景色を置くためのコース

`cargo run --locked -p bake -- course G:\AssetBankWork\pr88\course.glb` で、走行に使う道の形を Blender に渡せます。路面と左右の縁、ゲート、50 m ごとの目盛りが入ります。単位はメートルです。区間の名前と開始位置は各ノードの追加情報にも入れています。出力先のフォルダは先に作ります。既存のファイルには上書きしません。

## 車と街を変換する

入力、指示書、出力はすべて手元の作業場に置きます。指示書の中の相対パスは指示書を置いた場所が起点です。使ってよい素材だけを用意してください。

`cargo run --locked -p bake -- inspect model.glb` は、埋め込み画像と三角形の数などを表示します。相棒は M3.5 ではこの確認までです。

`cargo run --locked -p bake -- car car.json` は、2番の車の全段階を、車体、車輪、ハンドル、窓、灯りに分けます。部品の対応は [車の表](../../data/cars/car-2.json) を使います。描く頂点の位置と三角形は変えません。

```json
{"model":"car.glb","out":"assets"}
```

`cargo run --locked -p bake -- era era.json` は、建物と路面、夜景をまとめます。最終直線の店は奥行きが −X、正面が +X、道路に沿って −Z へ30 m の単位です。質感は赤が陰、緑が粗さ、青が金属です。法線は OpenGL の向きです。

```json
{"model":"boulevard.glb","color":"asphalt.jpg","normal":"normal.jpg","arm":"arm.jpg","sky":"night.hdr","out":"assets"}
```

車は `car-2.pak`、街は `era-1980.pak` と、それぞれの `-hi.pak` ができます。512角を超える段だけを追加のファイルに入れます。既存のファイルには上書きしません。`bake check` は基本のファイルごとの予算、描画範囲、画像の長さと検査値も調べます。

## 曲の pak を作る

Windows の手元の ffmpeg と ffprobe を使います。既存の曲から分離した FLAC と `song.json` を同じフォルダに用意します。入力は48 kHz、モノラルまたはステレオ、長さ270秒以内で、全部の音源のフレーム数がそろっている必要があります。

```powershell
cargo run --release -p bake -- song G:\AssetBankWork\pr88\music\eighties G:\AssetBankWork\pr88\packs
cargo run --release -p bake -- check G:\AssetBankWork\pr88\packs\song-eighties.pak
```

出力先を省くと入力のフォルダに保存します。既存の pak があるときは上書きせず失敗します。比較するときは別の出力先を指定してください。

`song.json` の `stems` は `vocals` と `backing`、または `vocals`、`bass`、`drums`、`other` の組です。ファイル名は同じフォルダ内の `.flac` を指定します。形式の詳細は [音の技術設計](../../docs/tech/audio.md#曲のデータ)にあります。

48 kHz の Ogg Vorbis に変換します。2本のときは歌を 192 kbps、伴奏を 256 kbps にします。4本のときは歌・太鼓・その他を各 128 kbps、低音だけをモノラル 64 kbps にします。合計はどちらも 448 kbps です。曲の pak が 12 MB を超えたら書き出しを止めます。

pak には元の `song.json`、`<役割>.ogg`、歌の大きさを20 msずつ測ったJSON配列 `vocal-level` を入れます。大きさはモノラルにまとめた歌のRMSを255倍して整数に丸め、0〜255に収めた値です。

`bake check` は48 MiBの予算、項目ごとの展開とCRC32、曲のメタデータ、Oggの復号と音源間のフレーム数を検査します。他の種類の pak は項目の一覧とCRC32まで検査します。

変換先はGitの外に置いてください。この道具は配布の可否を判断しません。実際の公開版への組み込みには素材ごとの確認が必要です。

## 手元の掛け声をまとめる

使用を許可された録音の Ogg Vorbis を用意し、手元の試遊版用の `companion.pak` を作れます。

```powershell
cargo run --release -p bake -- voice G:\AssetBankWork\pr88\calls G:\AssetBankWork\pr88\packs\companion.pak
cargo run --release -p bake -- check G:\AssetBankWork\pr88\packs\companion.pak
```

入力は48 kHz、モノラル、1本6秒以内、2 MiB以内です。`link.ogg`、`drive.ogg`、`smash.ogg`、`warp.ogg`、`miss.ogg`、`left.ogg`、`right.ogg`、`obstacle.ogg`、`full.ogg`、`finish.ogg`、`paper.ogg`、`scatter.ogg` のうち、用意したものだけを収録します。1本以上必要です。ほかの名前や WAV、JSON は読み込みません。

録音は変換せず、`voice/<名前>/01.ogg` に格納します。書き出す前に全録音を復号して検査し、pak を展開したバイト列が入力と一致することを確認します。追加のメタデータや元フォルダの名前は格納しません。出力先のフォルダを先に用意してください。既存のファイルは上書きしません。

この pak は許可された手元の試遊版専用です。Git の外に置き、公開版の素材一覧や配布物へ追加しないでください。
