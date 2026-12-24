# 曲の pak を作る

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
