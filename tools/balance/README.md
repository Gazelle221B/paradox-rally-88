# 収支とコースの計算

GDD の「計算」と書いた値を出したスクリプトです。Python の標準ライブラリだけで動きます。

```
cd tools/balance
python track.py     # コースが閉じるか、時代ごとの1周、88マイルに届く条件
python balance.py   # 連ねる・弾く・関わらないの5周の差
python cars.py      # 車3台の差
python checks.py    # 本文に出てくるそのほかの値と、規則の確かめ
```

`*_out.txt` が、GDD 0.3 の時点の結果です。数値を変えたら出し直して、GDD の表と合わせます。

```
python track.py > track_out.txt        # track_out.json も同じ場所に出る
python balance.py > balance_out.txt    # 約5分かかる
python cars.py > cars_out.txt
python checks.py > checks_out.txt
```

`balance.py` は、節の番号を付けると、その節だけを出します(例: `python balance.py 0 3`)。

`trace.py` は、`checks.py` の 12・13・15 の全場面を、1回(1/60 秒)ごとの入力と状態で JSON に書き出します。Rust の試験 S-5([走り](../../docs/tech/simulation.md#試験))が読みます。1場面が1ファイルで、合わせて約 54 MB です。Git には入れません。ファイルの形は `trace.py` の先頭にあります。

```
python tools/balance/trace.py <出力先のフォルダ>
```

場面を足すときは、`checks.py` の 12・13・15 で `scene("名前", ...)` を呼びます。名前がファイル名になります。

- 計算は、毎秒60回の計算で1周を進める形です。過去車の決まりは `docs/features/past-cars/design.md` の「状態と動き」、1回の中の順番は `docs/features/driving/design.md` の「1回の計算の順序」に合わせてあります(1台ごとの位置と状態、連結の待ち時間、射程、狙い、見送りと現れ直し、ミスした地点)。左右の動きは扱いません。
- `checks.py` の確かめのうち、規則に関わるもの: 7 = 復帰(全時代の登り・平地・下り)、12 = 狙った過去車とミスした地点(直前・同時・直後)、13 = 1回の計算の順序、15 = 過去車の位置の動き。
- 列の主のラインに合わせる代償は、計算では決まりません。仮に置いた感度としてだけ出しています。
- 比べているのは、36の作戦と、6つのニトロの使い方です。結果は、その中の最良で、上限ではありません。0.5秒より小さい差は、優劣として読みません。
