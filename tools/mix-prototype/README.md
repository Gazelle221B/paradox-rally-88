# 曲のつなぎ方の試作

ワープの曲の切り替えを試すための Python です。ゲーム本体には使わず、M2 で Rust に移すときの手本にします。

- `beats.py` — 曲の全拍、小節の頭、キーを調べて `beats.json` に書く
- `mix.py` — ラボ方式とEQミックス
- `fx.py` — カットイン(`cut`)、エコーアウト(`echo`)、ループロール(`roll`)、バックスピン(`spin`)、テープストップ(`tape`)

このフォルダの `songs/` に FLAC を置いて使います。ffmpeg と uv が必要です。

```sh
uv run --no-project --python 3.12 --with librosa python beats.py eighties=135 eurobeat=155
uv run --no-project --python 3.12 --with librosa --with pillow python mix.py eighties 18 eurobeat 21 up
uv run --no-project --python 3.12 --with numpy --with pillow python fx.py cut,eighties,modern,cut
```

`mix.py` の数字は、前の曲の開始小節と、次の曲の山の小節です。`fx.py` は山の小節を音量から自動で選びます。
