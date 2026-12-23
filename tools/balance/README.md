# 収支とコースの計算

GDD の「計算」と書いた値を出したスクリプトです。Python の標準ライブラリだけで動きます。

```
cd tools/balance
python track.py     # コースが閉じるか、時代ごとの1周、88マイルに届く距離
python balance.py   # 連ねる・弾く・見送るの5周の差
python cars.py      # 車3台の差
python checks.py    # 本文に出てくるそのほかの値
```

`*_out.txt` が、GDD 0.1 の時点の結果です。数値を変えたら出し直して、GDD の表と合わせます。
