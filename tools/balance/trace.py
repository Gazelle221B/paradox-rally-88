# -*- coding: utf-8 -*-
"""PARADOX RALLY 88: 検算(checks.py の 12・13・15)の全場面を、1回(1/60 秒)ごとに JSON へ書き出す。
試験 S-5(docs/tech/simulation.md の「検算との突き合わせ」)が、この出力を読んで Rust の過去車と比べる。

実行: python tools/balance/trace.py <出力先のフォルダ>
  1場面が1ファイル(<場面の名前>.json)。出力先は無ければ作る。同じ名前のファイルは上書きする。
  出力先に、この場面に無い .json があれば、何も書かずに止まる(古い場面を試験が読まないように)。
  出力は Git に入れない。数は丸めない。NaN と無限大は無い。

ファイルの形(過去車の番号は、すべて 0 始まり)
  {
    "name":  "12a-miss-exact",          場面の名前。ファイル名と同じ。頭の数字が checks.py の節
    "era":   "y1980",                   時代(track.py の ERAS の id)
    "start": <状態>,                    周の始め(1回目の計算の前)
    "ticks": [                          k 番目(0 始まり)が k 回目の計算。ゲートを通った回は入らない
      {
        "in": {                         入れる値
          "progress": f64,              この回に自車が動いたあとの、進んだ距離(m)。周の始めは 0
          "d":        f64,              この回に進んだ分(m)
          "fit":      [bool; 4],        過去車ごとの「ラインに合っているか」
          "in_band":  bool,             列の「帯の中か」。列が無い回にも値は入るが、使わない
          "nitro":    bool              この回にニトロを押したか。true の回は、必ず1本使う
        },
        "out": <状態>                   比べる値。段10 が終わったところ
      }, ...
    ]
  }

<状態>
  {
    "cars": [                           4台。番号の順
      {
        "state":    "app",              app / wait / pass / link / tgt / behind / gone
        "pos":      f64,                位置(m)。連結中は列の位置
        "wait":     int,                待ち時間(回)。連結しても 27 のまま。「近づく」「通過中」「狙い」に変わると 0
        "energy":   f64,                残りのエネルギー(本)。ミスした地点とスマッシュで消えると 0。
                                        現れ直せずに消えたときは、残りの値のまま
        "respawns": int,                現れ直しの残り回数
        "miss_at":  f64 または null,    ミスした地点(m)。クリーンなら null
        "arrived":  bool,               届いたことがあるか
        "back_in":  int                 現れ直すまでの残り(回)。通り過ぎた回の終わりに 360。0 になった回に現れ直すか消える
      }, ...
    ],
    "train":      [int],                列。連結した順(先頭が列の主)
    "queue":      [int],                待っている過去車。近い順
    "gauge":      f64,                  ゲージ(本)
    "nitro_left": int,                  ニトロが効いている残り(回)。押した回の段1で 107、段2で減るので、その回の終わりは 106
    "off":        int,                  帯から外れている回数。列が切れた回の終わりは 0
    "relink_in":  int                   連結し直せない残り(回)。列が切れた回の終わりは 120。0 より大きい値で終わった回の
                                        次の回は、待ち時間を数えない
  }
  検算が「その過去車はいない」とした過去車は、はじめから state が "gone"、energy が 0。

回すときの決まり
  - 段1(前の回の終わりの状態と progress で決める)、段2 のうち nitro_left を1減らす所、段5〜10 を、この順で回す。
  - 段7 の「左右が重なっているか」は、狙いだけを「重なっている」とする。
  - 待ち時間を数えない「ニトロが効いていた回」は、段2 で減らす前の nitro_left が 0 より大きい回。
  - 12a-miss-exact と 12a-miss-prev は、過去車の位置とミスした地点が、ちょうど同じ値になる場面。1ビットのずれで結果が変わる。
    JSON の数は、最も近い f64 に正しく読む(serde_json は、機能 float_roundtrip を入れないと、最後の1ビットがずれることがある)。
    位置の足し方も、検算と同じにする: 近づく・通過中 pos += 0.9 * d / 並ぶ pos += d / 狙い pos += d - 0.25。
"""
import contextlib, io, json, pathlib, sys
import balance as B
import checks
import track as T


def scenes():
    """checks.py の 12・13・15 をそのまま回し、場面ごとの記録を集める(確かめに落ちれば、ここで止まる)。"""
    checks.SCENES = got = []
    try:
        with contextlib.redirect_stdout(io.StringIO()):
            checks.check_12()
            checks.check_13()
            checks.check_15()
    finally:
        checks.SCENES = None
    return got


def document(name, kw, record):
    era = kw.get("era", B.ERA80)
    pressed = {k for k, t in enumerate(record[1:]) if t["in"]["nitro"]}
    assert kw.get("script") is None or pressed == set(kw["script"]), f"{name}: 押したのに効かなかった回がある"
    return dict(name=name, era=next(e[0] for e in T.ERAS if e[2:5] == era), start=record[0], ticks=record[1:])


def main(argv):
    sys.stdout.reconfigure(encoding="utf-8")
    if len(argv) != 1:
        sys.exit("使い方: python tools/balance/trace.py <出力先のフォルダ>")
    out = pathlib.Path(argv[0])
    docs = [document(*s) for s in scenes()]
    names = {d["name"] + ".json" for d in docs}
    assert len(names) == len(docs), "場面の名前が重なっている"
    out.mkdir(parents=True, exist_ok=True)
    stale = sorted(p.name for p in out.glob("*.json") if p.name not in names)
    if stale:
        sys.exit(f"{out} に、この場面に無い .json がある。消してから出し直す: {', '.join(stale)}")
    for d in docs:
        text = json.dumps(d, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
        (out / (d["name"] + ".json")).write_text(text + "\n", encoding="utf-8", newline="\n")
        print(f"{d['name']}.json: {len(d['ticks'])} 回")
    print(f"{len(docs)} 場面、{sum(len(d['ticks']) for d in docs)} 回")


if __name__ == "__main__":
    main(sys.argv[1:])
