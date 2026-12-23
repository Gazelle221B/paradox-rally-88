# 収支とコースの計算

GDD の「計算」と書いた値を出したスクリプトです。Python の標準ライブラリだけで動きます。

```
cd tools/balance
python track.py     # コースが閉じるか、時代ごとの1周、88マイルに届く距離
python balance.py   # 連ねる・弾く・関わらないの5周の差
python cars.py      # 車3台の差
python checks.py    # 本文に出てくるそのほかの値
```

`*_out.txt` が、GDD 0.2 の時点の結果です。数値を変えたら出し直して、GDD の表と合わせます。

```
python track.py > track_out.txt        # track_out.json も同じ場所に出る
python balance.py > balance_out.txt    # 数分かかる
python cars.py > cars_out.txt
python checks.py > checks_out.txt
```

- 計算は、規則どおりに1周を走らせる形です(過去車の位置、連結の待ち時間、射程、狙い、見送りと現れ直し、ミス地点)。左右の動きは扱いません。
- 列の主のラインに合わせる代償は、計算では決まりません。仮に置いた感度としてだけ出しています。
- ニトロの使い方は、用意した方針の中の最良です。上限ではありません。0.5秒より小さい差は、優劣として読みません。
