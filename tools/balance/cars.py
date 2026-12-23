# -*- coding: utf-8 -*-
"""PARADOX RALLY 88: 車3台の性能差の検算。実行: py cars.py
数値はすべて仮。決定ファイル(fable-decisions.md)3.9 の表に対応する。"""
import track as T

MPH = T.MPH
X, Y, O, PTS, TOTAL = T.build()
DIRT = ("ancient", "medieval", "earlymod")     # 未舗装として扱う時代(古代・中世・近世)

CARS = [  # 名前, 最高速, 加速, 横グリップ(舗装), 横グリップ(未舗装), 縦グリップ(未舗装)。すべて基準の車に対する倍率
    ("#2 つり合い(基準)", 1.00, 1.00, 1.000, 1.00, 1.00),
    ("#4 曲がる。荒れ地に弱い", 1.00, 1.00, 1.025, 0.99, 0.93),
    ("#3 重くて頑丈。弾くのが得意(スマッシュ倍率 1.40、こすりに強い。ここでは周回だけ見る)", 1.00, 1.00, 0.99, 0.99, 1.00),
]

def lap(car, era):
    name, vm, am, lat_p, lat_d, long_d = car
    eid, ename, mla, mlo, evm = era
    dirt = eid in DIRT
    keep = dict(T.CAR)
    T.CAR["vtop"] = keep["vtop"] * vm
    T.CAR["a0"] = keep["a0"] * am
    try:
        mlo2 = mlo * (long_d if dirt else 1.0)
        mla2 = mla * (lat_d if dirt else lat_p)
        prof, t, vend = T.steady_lap(PTS, mla2, mlo2, evm)
        vI = [q for q in prof if q["id"] == "J"][0]["v"]          # すり鉢の出口速度
        x88, _ = T.dist_to_88(vI, max(mlo2, 0.70))                # 最終直線で 88 mph に届く距離
        lo, hi = 0.0, 30.0                                        # 単独で 88 に届く、すり鉢出口の境目
        for _ in range(40):
            mid = (lo + hi) / 2
            if T.dist_to_88(mid, max(mlo2, 0.70))[0] <= T.V["J"]:
                hi = mid
            else:
                lo = mid
    finally:
        T.CAR.update(keep)
    return t, vend / MPH, vI / MPH, x88, hi / MPH

if __name__ == "__main__":
    print("時代ごとの理想ラップ。括弧は基準の車(#2)との差。x88 = すり鉢をきれいに出たとき、最終直線 %d m のうち 88 mph に届くまでの距離。境目 = 単独で届く、すり鉢出口の最低速度" % T.V["J"])
    base = {}
    for car in CARS:
        print(car[0] + f"(最高速 ×{car[1]:.2f} / 加速 ×{car[2]:.2f} / 横 舗装 ×{car[3]:.3f}・未舗装 ×{car[4]:.3f} / 未舗装の縦 ×{car[5]:.2f})")
        tot = 0.0
        for era in T.ERAS:
            t, vg, vI, x88, vmin = lap(car, era)
            if car is CARS[0]:
                base[era[0]] = t
            tot += t - base[era[0]]
            print(f"   {era[1]:<18} {t:6.2f} 秒({t - base[era[0]]:+.2f}) / すり鉢出口 {vI:4.1f} mph / ゲート {vg:4.1f} mph / x88 {x88:3.0f} m / 境目 {vmin:4.1f} mph")
        print(f"   7時代の差の平均 {tot / len(T.ERAS):+.2f} 秒")

    print("\n参考1: 最高速と加速に差を付けると何が起きるか(最高速 ×1.02、加速 ×1.04、横 ×0.985 の車)")
    ref = ("参考", 1.02, 1.04, 0.985, 0.985, 1.00)
    for era in T.ERAS:
        t, vg, vI, x88, vmin = lap(ref, era)
        print(f"   {era[1]:<18} {t:6.2f} 秒({t - base[era[0]]:+.2f}) / x88 {x88:3.0f} m(最終直線の {x88 / T.V['J'] * 100:.0f}%)/ 境目 {vmin:4.1f} mph")
    print("   → 止まった状態(0 mph)からでも単独で 88 に届く。最終コーナーの失敗に意味が無くなるので、最高速と加速は3台で同じにする")

    print("\n参考2: #3 のスマッシュ倍率 1.40 の効き(1970-80年代、5周。基準の車の単独との差)")
    import balance as B
    solo = B.race("----")["total"]
    keep = B.P["PREMIUM"]
    for prem in (1.25, 1.40):
        B.P["PREMIUM"] = prem
        b1 = solo - B.race("SSSS")["total"]; b2 = solo - B.race("XXXX")["total"]; f = solo - B.race("SSCC")["total"]
        print(f"   倍率 {prem:.2f}: 全部スマッシュ(次の直線で弾く) {b1:+.2f} / 全部スマッシュ(届いた場所で弾く) {b2:+.2f} / 前の2台を弾き後ろの2台を連結 {f:+.2f}")
    B.P["PREMIUM"] = keep
