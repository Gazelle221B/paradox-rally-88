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

## 大きさと読み込みの予算を検査する

bake check <file.pak> は項目の展開と CRC、曲・声の復号、車と景色の基本・詳細ヘッダー、画像と描画範囲を検査します。大きい画像の -hi.pak は、同じフォルダの基本 pak と種類・配列・検査値が一致する必要があります。基本だけでも検査できます。隣に詳細がある場合は組み合わせも調べます。

~~~powershell
cargo run --locked -p bake -- check local/M35/assets/car-2.pak
cargo run --locked -p bake -- check local/M35/assets
cargo run --locked -p bake -- check local/M35/assets local/Web-M35/dist
~~~

フォルダを指定すると、その直下の .pak をすべて検査します。基本の pak、曲、仮の声を合計し、大きい画像は別に表示します。Web フォルダを加えると、配下のページ・スクリプト・CSS・wasm・その他のファイルを再帰的に合計します。後の周の曲なども含めるため、これは指定した一式をすべて読み込む場合の上限です。最初に1曲だけ読む場合の転送量と区別してください。Web を省略した結果は素材だけの小計です。

単位は十進数の MB です。1 MB は1,000,000バイトで、境界と同じ大きさは通ります。pak はそれぞれ48 MB以内、基本の車10 MB、基本の時代24 MB、core 2 MB、既定の相棒5 MB、曲12 MB以内を確認します。ページと wasm の一式は7 MB以内、詳細を除いた素材と Web の合計は60 MB以内です。詳細 pak にも48 MBの上限を適用します。空の素材フォルダ、詳細だけの組、組み合わせが異なる詳細、シンボリックリンク、上限超過は失敗します。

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

`bake check` は48 MBの予算、項目ごとの展開とCRC32、曲のメタデータ、Oggの復号と音源間のフレーム数を検査します。車と景色は上記の基本・詳細の整合性も検査します。

変換先はGitの外に置いてください。この道具は配布の可否を判断しません。実際の公開版への組み込みには素材ごとの確認が必要です。

## 手元の掛け声をまとめる

使用を許可された録音の Ogg Vorbis を用意し、手元の試遊版用の `companion.pak` を作れます。

```powershell
cargo run --release -p bake -- voice G:\AssetBankWork\pr88\calls G:\AssetBankWork\pr88\packs\companion.pak
cargo run --release -p bake -- check G:\AssetBankWork\pr88\packs\companion.pak
```

入力は48 kHz、モノラル、1本6秒以内、2 MiB以内です。`link.ogg`、`drive.ogg`、`smash.ogg`、`warp.ogg`、`miss.ogg`、`left.ogg`、`right.ogg`、`obstacle.ogg`、`full.ogg`、`finish.ogg`、`paper.ogg`、`scatter.ogg` のうち、用意したものだけを収録します。1本以上必要です。ほかの名前や WAV、JSON は読み込みません。

録音は変換せず、`voice/<名前>/01.ogg` に格納します。書き出す前に全録音を復号して検査し、pak を展開したバイト列が入力と一致することを確認します。追加のメタデータや元フォルダの名前は格納しません。出力先のフォルダを先に用意してください。既存のファイルは上書きしません。

この pak はコードのリポジトリには入れません。GitHub Pages の配布物へ含めるのは、ユーザーの承認のうえ `data/release.json` に登録したときだけです(D-067)。
