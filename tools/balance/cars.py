# -*- coding: utf-8 -*-
"""PARADOX RALLY 88: 車3台の性能差の検算。実行: python cars.py
数値はすべて仮。docs/features/cars/design.md の表に対応する。

比べ方の決まり
- 車の違いは、その車の値をすべて同時に入れて比べる。1つの値だけを変えた結果は「倍率だけの効き」と分けて書く
- 最高速と加速は「エンジンの値」。路面で実際に出る加速は、縦グリップの上限(0.75 × 縦グリップ × g)で頭打ちになる
- 未舗装の時代(古代・中世・近世)の滑走路(すり鉢・最終直線・出口直線)には、車の差を入れない。
  3台とも「時代の値と下限 0.70 の大きいほう」を使う(近世の横は 0.72、ほかは 0.70)。舗装の時代は、滑走路も道のほかの所と同じ扱い
"""
import track as T
import balance as B

MPH = T.MPH
X, Y, O, PTS, TOTAL = T.build()
DIRT = ("ancient", "medieval", "earlymod")     # 未舗装として扱う時代(古代・中世・近世)

CARS = [  # 名前, 最高速, 加速, 横(舗装), 横(未舗装), 縦(未舗装), スマッシュで戻る倍率。倍率はすべて基準の車に対する値
    ("#2 つり合い(基準)", 1.00, 1.00, 1.000, 1.00, 1.00, 1.00),
    ("#4 曲がる。荒れ地に弱い", 1.00, 1.00, 1.025, 0.99, 0.93, 1.00),
    ("#3 頑丈。弾くのが得意", 1.00, 1.00, 0.990, 0.99, 1.00, 1.25),
]
REF = ("参考(最高速 +2%、加速 +4%、横 −1.5%)", 1.02, 1.04, 0.985, 0.985, 1.00, 1.00)

def grips_of(car, era):
    """その車が、その時代で使う (横グリップ, 縦グリップ, 滑走路で使う値)。
    滑走路で使う値は、未舗装の時代だけ (横, 縦) を返す(車の差を入れない)。舗装の時代は None(道のほかの所と同じ式)。"""
    eid, ename, mla, mlo, evm = era
    if eid in DIRT:
        return mla * car[4], mlo * car[5], (max(mla, T.FINISH_FLOOR), max(mlo, T.FINISH_FLOOR))
    return mla * car[3], mlo, None

def with_engine(car, fn):
    """最高速と加速の倍率を一時的に入れて fn を呼ぶ。"""
    keep = dict(T.CAR)
    T.CAR["vtop"] = keep["vtop"] * car[1]
    T.CAR["a0"] = keep["a0"] * car[2]
    try:
        return fn()
    finally:
        T.CAR.update(keep)

def lap(car, era):
    """理想走行の1周。戻り値: (秒, ゲートの速度 mph, すり鉢の出口 mph, 88 に届く位置 m, 単独で届く入口の最低速度 mph)"""
    mla, mlo, fin = grips_of(car, era)
    mlo_j = fin[1] if fin else mlo            # 最終直線で使う縦グリップ
    def run():
        prof, t, vend = T.steady_lap(PTS, mla, mlo, era[4], finish=fin)
        vI = [q for q in prof if q["id"] == "J"][0]["v"]
        vg, x88, _ = T.final_straight(vI, mlo_j)
        return t, vg / MPH, vI / MPH, x88, T.gate_threshold(mlo_j)
    return with_engine(car, run)

def five_laps(car, era, plan, **kw):
    """その車の値をすべて入れた5周(方針は探した範囲での最良)。"""
    mla, mlo, fin = grips_of(car, era)
    keep = B.P["PREMIUM"]
    B.P["PREMIUM"] = car[6]
    try:
        if plan == "best":
            return with_engine(car, lambda: B.best_plan(era=(mla, mlo, era[4], fin), **kw))
        return with_engine(car, lambda: B.best_race(plan, era=(mla, mlo, era[4], fin), **kw))
    finally:
        B.P["PREMIUM"] = keep

if __name__ == "__main__":
    J = T.V["J"]
    print(f"=== 1. 時代ごとの理想ラップ(括弧は基準の車との差。最終直線 {J} m。判定 {T.JUDGE_MPH:.1f} mph)===")
    base = {}
    for car in CARS:
        print(car[0] + f"(最高速 ×{car[1]:.2f} / 加速 ×{car[2]:.2f} / 横 舗装 ×{car[3]:.3f}・未舗装 ×{car[4]:.3f} / 未舗装の縦 ×{car[5]:.2f} / スマッシュで戻る倍率 ×{car[6]:.2f})")
        tot = 0.0
        for era in T.ERAS:
            t, vg, vI, x88, th = lap(car, era)
            if car is CARS[0]:
                base[era[0]] = t
            tot += t - base[era[0]]
            print(f"   {era[1]:<22} {t:6.2f} 秒({t - base[era[0]]:+.2f}) / すり鉢の出口 {vI:4.1f} mph / ゲート {vg:4.1f} mph / 88 に届く位置 {x88:3.0f} m / 単独で届く入口の最低速度 {th:4.1f} mph")
        print(f"   7時代の差の平均 {tot / len(T.ERAS):+.2f} 秒")

    print("\n=== 2. 最高速と加速に差を付けると何が起きるか ===")
    print(REF[0])
    v_clean = lap(CARS[0], T.ERAS[3])[2]
    for era in T.ERAS:
        t, vg, vI, x88, th = lap(REF, era)
        mla, mlo, fin = grips_of(REF, era)
        stop = with_engine(REF, lambda: T.final_straight(0.0, fin[1] if fin else mlo)[0] / MPH)
        print(f"   {era[1]:<22} {t:6.2f} 秒({t - base[era[0]]:+.2f}) / きれいに出て 88 に届く位置 {x88:3.0f} m(最終直線の {x88 / J * 100:.0f}%)"
              f" / 単独で届く入口の最低速度 {th:4.1f} mph(基準の車は {lap(CARS[0], era)[4]:4.1f})/ 入口で止まったときのゲート {stop:4.1f} mph")
    th80 = lap(REF, T.ERAS[3])[4]
    n_ok = max(n for n in range(0, 12) if v_clean * 0.85 ** n >= th80)
    print(f"   → 1970-80年代の境目が {lap(CARS[0], T.ERAS[3])[4]:.1f} → {th80:.1f} mph に下がる。すり鉢を {v_clean:.1f} mph で出る車は、{n_ok} 回こすっても届く(基準の車は 3 回が境目)。")
    print("     30 mph の復帰からも届き、現代と超未来では入口で止まっても届く。最終コーナーの失敗が未達につながらなくなるので、最高速と加速は3台で同じにする")

    print("\n=== 3. 5周の合計(1970-80年代を5周。車の値をすべて同時に入れる。代償 0%)===")
    era80 = T.ERAS[3]
    ref = {}
    for car in CARS:
        rows = []
        for name, plan in (("過去車がいない", B.NONE), ("全部弾く", "SSSS"), ("全部連結(最後まで)", "CCCC"), ("総当たりの最良", "best")):
            r = five_laps(car, era80, plan)
            if car is CARS[0]:
                ref[name] = r["total"]
            rows.append((name, r))
        print(car[0])
        for name, r in rows:
            extra = f"(作戦 {r['plan']}。スマッシュ {r['smashes']} / 連結 {r['links']} 回)" if name == "総当たりの最良" else f"(スマッシュ {r['smashes']} / 連結 {r['links']} 回)"
            print(f"   {name:<14} {r['total']:6.2f} 秒 / 基準の車の同じ作戦との差 {r['total'] - ref[name]:+.2f} / 基準の車の「過去車がいない」より {ref['過去車がいない'] - r['total']:+.2f} 秒速い {extra}")

    print("\n=== 4. #3 の「スマッシュで戻る倍率 1.25」だけの効き(基準の車のグリップのまま、倍率だけを変える)===")
    only = ("倍率だけ", 1.00, 1.00, 1.000, 1.00, 1.00, 1.25)
    for name, plan in (("全部弾く", "SSSS"), ("総当たりの最良", "best")):
        r = five_laps(only, era80, plan)
        print(f"   {name:<10} {r['total']:6.2f} 秒(倍率 1.00 の {ref[name]:.2f} 秒より {ref[name] - r['total']:+.2f} 秒速い)" + (f" 作戦 {r['plan']}" if plan == "best" else ""))
    r3 = five_laps(CARS[2], era80, "SSSS")
    print(f"   #3 の値をすべて入れた「全部弾く」は {r3['total']:.2f} 秒。基準の車の「全部弾く」{ref['全部弾く']:.2f} 秒との差 {r3['total'] - ref['全部弾く']:+.2f} 秒、"
          f"基準の車の「全部連結」{ref['全部連結(最後まで)']:.2f} 秒との差 {r3['total'] - ref['全部連結(最後まで)']:+.2f} 秒")

    print("\n=== 5. すり鉢で何回こすっても 88 に届くか(1970-80年代。こすり1回で、#2 と #4 は速度 −15%、#3 は −10%)===")
    for car, keep in ((CARS[0], 0.85), (CARS[1], 0.85), (CARS[2], 0.90)):
        t, vg, vI, x88, th = lap(car, era80)
        n_ok = max(n for n in range(0, 12) if vI * keep ** n >= th)
        print(f"   {car[0]:<16} すり鉢の出口 {vI:.1f} mph / 単独で届く入口の最低速度 {th:.1f} mph / {n_ok} 回まで届く"
              f"({n_ok} 回で {vI * keep ** n_ok:.1f} mph、{n_ok + 1} 回で {vI * keep ** (n_ok + 1):.1f} mph)")
