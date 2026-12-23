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

- 計算は、毎秒60回の計算で1周を進める形です。過去車の決まりは `docs/features/past-cars/design.md` の「状態と動き」、1回の中の順番は `docs/features/driving/design.md` の「1回の計算の順序」に合わせてあります(1台ごとの位置と状態、連結の待ち時間、射程、狙い、見送りと現れ直し、ミスした地点)。左右の動きは扱いません。
- `checks.py` の確かめのうち、規則に関わるもの: 7 = 復帰(全時代の登り・平地・下り)、12 = 狙った過去車とミスした地点(直前・同時・直後)、13 = 1回の計算の順序、15 = 過去車の位置の動き。
- 列の主のラインに合わせる代償は、計算では決まりません。仮に置いた感度としてだけ出しています。
- 比べているのは、36の作戦と、6つのニトロの使い方です。結果は、その中の最良で、上限ではありません。0.5秒より小さい差は、優劣として読みません。
