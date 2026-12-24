# 素材の置き場と取り出し方

素材そのものは Git に入れません。リポジトリに置くのは、名前・大きさ・ハッシュの目録と、出し入れの道具だけです。

## 置き場

| 種類 | 手元 | 控え |
|---|---|---|
| このゲームのために入れた Asset Store の素材(主役の車3台を含む24件) | `G:\AssetStoreCache` | Google ドライブ |
| 無料の素材(CC0。路面、空、煙と火。47件) | `G:\AssetBankWork\pr88\cc0` | Google ドライブ |
| 以前から手持ちの Asset Store の素材(30件、約52GB) | `D:\UnityCache` | なし。Package Manager から取り直せる |

- 控えは `PARADOX RALLY 88/Assets/`(非公開)。
- 当面使わない素材は、控えだけにして手元から消してよい。試作で使うのは1970〜80年代、古代、共通の素材と、車 #2。
- G ドライブの空きが 80GB を切ったら `trim` で空ける。

## 使い方

```
python tools/assets/asset.py status             一覧と空き容量
python tools/assets/asset.py find rock prefab   中身をファイル名で探す(手元に無くてもよい)
python tools/assets/asset.py get castle         必要になったらドライブから戻す
python tools/assets/asset.py evict castle       手元だけ消す
python tools/assets/asset.py trim --free 80     空きが 80GB になるまで大きい順に消す
```

- 戻すときと消すときに、SHA-256 で中身を確かめます。送信が終わっていないものは消しません。
- 新しい素材は `tools/assets/sources.tsv` に1行足し、`python tools/assets/scan.py`、`asset.py put` の順に動かします。
- Unity へ取り込んだら、AssetBank の `docs/purchases.md` にも書きます。

## 公開前に確かめること

新しく入れた21件は、商品ページの「Open in Unity」からそのまま入り、購入の操作はしていません。ただし、アカウントの購入一覧には出てきません。**4時代版で使う5点(1980s Classic Car #2、LVE 2019、Realistic Dinosaur Pack、Ferns Package、Japanese Night City)は、2026-12-25 にユーザーが購入済みと確認しました(D-067)。1.0 以降で使う残りの有料素材の権利確認は引き続き [#6](https://github.com/Gazelle221B/paradox-rally-88/issues/6) で管理します。**
