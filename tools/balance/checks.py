# -*- coding: utf-8 -*-
"""PARADOX RALLY 88: 決定ファイル(fable-decisions.md)の本文にだけ出てくる数字の検算。
実行: py checks.py > checks_out.txt
track.py / balance.py / cars.py の控えに載っていない値を、ここでまとめて出す。数値はすべて仮。"""
import itertools
import track as T
import balance as B
import cars as C

MPH, G = T.MPH, T.G
X, Y, O, PTS, TOTAL = T.build()
JLEN = T.V["J"]
J0 = [p["s"] for p in PTS if p["id"] == "J"][0]


def with_finish(fin, fn):
    """滑走路(グリップの下限 0.70 をかける区間)を一時的に差し替えて fn を呼ぶ。"""
    keep = T.FINISH
    T.FINISH = tuple(fin)
    try:
        return fn()
    finally:
        T.FINISH = keep


def lap_and_free(mla, mlo, fin):
    def run():
        _, t, v = T.steady_lap(PTS, mla, mlo)
        return t, v / MPH, T.free_run_A(PTS, mla, mlo)
    return with_finish(fin, run)


def t_0_60(mu, grade=0.0):
    v, t, dt = 0.0, 0.0, 1 / 2000
    while v < 60 * MPH:
        a = T.CAR["a0"] * (1 - (v / T.CAR["vtop"]) ** 2)
        a = min(a, mu * G * T.K_TRAC) - G * grade
        v += a * dt
        t += dt
    return t


def threshold(mu, slip, nitro):
    """最終直線 260 m で 88 mph に届く、すり鉢出口の最低速度(mph)。止まっても届くなら 0。"""
    if T.dist_to_88(0.0, mu, slip, nitro)[0] <= JLEN:
        return 0.0
    lo, hi = 0.0, 70.0
    for _ in range(40):
        mid = (lo + hi) / 2
        if T.dist_to_88(mid * MPH, mu, slip, nitro)[0] <= JLEN:
            hi = mid
        else:
            lo = mid
    return hi


if __name__ == "__main__":
    print("=== 1. 指針のグリップをそのまま使った場合(D14、D15)===")
    rows = [
        ("古代 横0.45/縦0.45、最終直線だけ硬い(指針のまま)", 0.45, 0.45, ("J",)),
        ("古代 横0.60/縦0.45、最終直線だけ硬い(D15 だけ)", 0.60, 0.45, ("J",)),
        ("古代 横0.60/縦0.45、滑走路3区間(D14 + D15。今の決まり)", 0.60, 0.45, T.FINISH),
        ("1970-80年代 横0.80/縦0.80(今の決まり)", 0.80, 0.80, T.FINISH),
    ]
    for name, mla, mlo, fin in rows:
        t, vg, fr = lap_and_free(mla, mlo, fin)
        print(f"  {name:<40} 理想の1周 {t:6.2f} 秒({t / 1.7778:4.1f} 小節)/ ゲート {vg:4.1f} mph / 出口直線でアクセルを踏める距離 {fr:4.1f} m")

    print("\n=== 2. 0→60 mph(1970-80年代。3.1 の表)===")
    print(f"  平地 {t_0_60(0.80):.2f} 秒 / 0.5% の下り(最終直線)では {t_0_60(0.80, -0.005):.2f} 秒")

    print("\n=== 3. 時代ごとの、88 mph に届く境目(3.5 の表)===")
    for eid, name, mla, mlo, vm in T.ERAS:
        x1 = T.dist_to_88(0.0, mlo, 0.02, False)[0]
        print(f"  {name:<18} 単独 {threshold(mlo, 0, False):4.1f} mph / ニトロ1本 {threshold(mlo, 0, True):4.1f} mph / 連結1台は 0 mph から {x1:3.0f} m(260 m 以内なら届く)")

    print("\n=== 4. 超未来の最高速を上げた場合(3.1)===")
    for vm in (1.00, 1.05, 1.10, 1.12, 1.20):
        prof, t, v = T.steady_lap(PTS, 1.20, 1.20, vm)
        x88 = next((q["s"] - J0 for q in prof if q["id"] == "J" and q["v"] >= T.V88), None)
        pct = "届かない" if x88 is None else f"最終直線の {x88 / JLEN * 100:.0f}% 地点"
        print(f"  最高速 ×{vm:.2f}: 1周 {t:.2f} 秒 / 88 mph に届くのは {pct} / ゲート {v / MPH:.1f} mph")

    print("\n=== 5. 全部連結の得の内訳(4.3 の式と、4.5 の +9.46 秒の差)===")
    base = B.simulate("----", use_nitro=False)["lap"]
    solo = B.race("----")
    link = B.race("CCCC")
    link_no_nitro = B.race("CCCC", use_nitro=False)
    slip = base * 5 - link_no_nitro["total"]
    nitro = base * 5 - link["total"] - slip
    seed = base * 5 - solo["total"]
    print(f"  ニトロなしの単独5周 {base * 5:.2f} 秒 / 開始時の1本を使う単独5周 {solo['total']:.2f} 秒(開始時の1本の得 {seed:.2f} 秒)")
    print(f"  全部連結・ニトロなし 5周 {link_no_nitro['total']:.2f} 秒 → スリップだけの得 {slip:.2f} 秒(1周 {slip / 5:.2f} 秒)")
    print(f"  全部連結 5周 {link['total']:.2f} 秒(ニトロ {link['used']} 本)→ ニトロの得 {nitro:.2f} 秒 = 1本あたり {nitro / link['used']:.3f} 秒")
    print(f"  単独(開始時の1本を使う)との差 = {slip:.2f} + {nitro:.2f} − {seed:.2f} = {slip + nitro - seed:.2f} 秒")
    print("  4.3 の式: 2.03 秒/周 × 5 = 10.1 秒(1本 0.35 秒で数え、比べる相手の1本を引かない)")

    print("\n=== 6. #4 の1レースの差(時代の並びごと。マイナスが速い。3.9)===")
    car4 = C.CARS[1]
    d = {}
    for era in T.ERAS:
        d[era[0]] = C.lap(car4, era)[0] - C.lap(C.CARS[0], era)[0]
    print("  1周の差: " + " / ".join(f"{k} {v:+.2f}" for k, v in d.items()))
    v10 = sum(d[k] for k in ("y1980", "ancient", "medieval", "modern", "farfut"))
    print(f"  1.0 の5時代(80年代・古代・中世・現代・超未来): {v10:+.2f} 秒")
    mids = [k for k in d if k not in ("y1980", "farfut")]
    tots = []
    for m in itertools.permutations(mids, 3):
        if m[0] in ("modern", "nearfut"):       # 80年代の次に現代と近未来は置かない
            continue
        tots.append(d["y1980"] + d["farfut"] + sum(d[k] for k in m))
    print(f"  7時代の並び {len(tots)} 通り: {min(tots):+.2f} 〜 {max(tots):+.2f} 秒")
    lineup5 = [m for m in itertools.permutations(("ancient", "medieval", "modern"), 3) if m[0] != "modern"]
    print(f"  1.0(5時代)の並び {len(lineup5)} 通り")
