# -*- coding: utf-8 -*-
"""PARADOX RALLY 88: 文書の本文にだけ出てくる数字の検算。
実行: python checks.py > checks_out.txt
track.py / balance.py / cars.py の控えに載っていない値を、ここでまとめて出す。数値はすべて仮。"""
import itertools, math
import track as T
import balance as B
import cars as C

MPH, G = T.MPH, T.G
X, Y, O, PTS, TOTAL = T.build()
JLEN = T.V["J"]
J0 = [p["s"] for p in PTS if p["id"] == "J"][0]
ERA80 = (0.80, 0.80, 1.0)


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
        v += T.accel(v, T.CAR["vtop"], 1.0, mu, grade) * dt
        t += dt
    return t


def run_from(v0, wait, mu=0.80, t_end=8.0):
    """平らな直線。wait 秒は動けず、そのあと v0 から全開。0.5秒ごとの (秒, 位置 m, 速度 m/s) を返す。"""
    v, x, t, dt, out = v0, 0.0, 0.0, 1 / 1000, {}
    marks = [3.0, 4.0, 6.0, 8.0]
    while t < t_end + 1e-9:
        if t >= wait:
            v += T.accel(v, T.CAR["vtop"], 1.0, mu, 0.0) * dt
            x += v * dt
        t += dt
        for m in marks:
            if m not in out and t >= m:
                out[m] = (x, v)
    return out


def old_design(fn):
    """0.1 の値(最高速 91.7 mph、最終直線 260 m、高低差 −1.5 m)に一時的に戻して fn を呼ぶ。"""
    keep = (T.CAR["vtop"], T.V["J"], T.DZ["J"])
    T.CAR["vtop"], T.V["J"], T.DZ["J"] = 41.0, 260, -1.5
    try:
        return fn()
    finally:
        T.CAR["vtop"], T.V["J"], T.DZ["J"] = keep


def with_judge(mph, fn):
    keep = T.V88
    T.V88 = mph * MPH
    try:
        return fn()
    finally:
        T.V88 = keep


if __name__ == "__main__":
    print("=== 1. 88 の判定: 0.1 の値と 0.2 の値の比べ(1970-80年代。単独、ニトロなし)===")
    v_clean = [q for q in T.steady_lap(PTS, 0.80, 0.80)[0] if q["id"] == "J"][0]["v"] / MPH
    cases = [("きれいに出る", v_clean), ("こすり2回", v_clean * 0.85 ** 2), ("こすり3回", v_clean * 0.85 ** 3),
             ("こすり4回", v_clean * 0.85 ** 4), ("復帰(30 mph)", 30.0), ("入口で止まる", 0.0)]
    def gates():
        return [T.final_straight(v * MPH, 0.80)[0] / MPH for _, v in cases]
    g_old = old_design(gates)
    g_new = gates()
    print("  すり鉢の出方        出口 mph   0.1(最高速 91.7 mph、最終直線 260 m)  0.2(最高速 100 mph、最終直線 180 m)")
    for (name, v), a, b in zip(cases, g_old, g_new):
        print(f"  {name:<14} {v:6.1f}     {a:6.2f} mph                          {b:6.2f} mph")
    print(f"  ゲートでの速度の幅(きれいに出る − 入口で止まる): 0.1 は {g_old[0] - g_old[-1]:.2f} mph / 0.2 は {g_new[0] - g_new[-1]:.2f} mph")
    for mph in (87.5, 88.0):
        o_ = old_design(lambda: with_judge(mph, lambda: T.gate_threshold(0.80)))
        n_ = with_judge(mph, lambda: T.gate_threshold(0.80))
        print(f"  判定 {mph:.1f} mph のとき、単独で届く入口の最低速度: 0.1 は {o_:.1f} mph / 0.2 は {n_:.1f} mph")
    print("  最終直線の長さを 1 m 変えたときの、単独で届く入口の最低速度(0.2 の値。ゲートの位置の調整幅)")
    print("    " + " / ".join(f"{L} m: {T.gate_threshold(0.80, L=float(L)):.1f} mph" for L in (176, 178, 179, 180, 181, 182, 184)))

    def at_vtop(vtop, fn):
        """車の素の最高速を一時的に差し替えて fn を呼ぶ。"""
        keep = T.CAR["vtop"]
        T.CAR["vtop"] = vtop
        try:
            return fn()
        finally:
            T.CAR["vtop"] = keep

    target = T.gate_threshold(0.80)
    print(f"  最高速を変え、単独で届く入口の最低速度が今({target:.1f} mph)に最も近くなる最終直線の長さを選んだとき(1 m 刻み。勾配は今と同じ)")
    for name, vt in (("91.7 mph(0.1 の値)", 41.0), ("100 mph(0.2 の値)", 100 * MPH), ("105 mph", 105 * MPH), ("110 mph", 110 * MPH)):
        def pick():
            lo_, hi_ = 60, 400          # 入口の最低速度は、直線が長いほど下がる
            while hi_ - lo_ > 1:
                mid = (lo_ + hi_) // 2
                if T.gate_threshold(0.80, L=float(mid)) > target:
                    lo_ = mid
                else:
                    hi_ = mid
            L_ = min((lo_, hi_), key=lambda q: abs(T.gate_threshold(0.80, L=float(q)) - target))
            vc, x88, _ = T.final_straight(v_clean * MPH, 0.80, L=float(L_))
            vs = T.final_straight(0.0, 0.80, L=float(L_))[0]
            v_, t_ = 80 * MPH, 0.0
            while v_ < T.V88:
                v_ += T.accel(v_, T.CAR["vtop"], 1.0, 0.80, T.DZ["J"] / T.V["J"]) / 2000
                t_ += 1 / 2000
            return L_, vc / MPH, x88, vs / MPH, T.gate_threshold(0.80, L=float(L_)), t_
        L_, vc, x88, vs, th, t80 = at_vtop(vt, pick)
        print(f"    最高速 {name:<16} 最終直線 {L_:3d} m / きれいに出て {vc:5.1f} mph(88 に届くのはゲートの {L_ - x88:4.1f} m 手前)/ 入口で止まると {vs:4.1f} mph"
              f" / 幅 {vc - vs:4.2f} mph / 入口の最低速度 {th:4.1f} mph / 80 → 88 mph は {t80:.2f} 秒")
    short = at_vtop(41.0, lambda: [(L, T.final_straight(v_clean * MPH, 0.80, L=float(L))[0] / MPH, T.gate_threshold(0.80, L=float(L))) for L in (240, 220, 180)])
    print("  最高速 91.7 mph のまま、最終直線だけを短くしたとき: "
          + " / ".join(f"{L} m: きれいに出て {vc:.1f} mph" + (f"(入口の最低速度 {th:.1f} mph)" if vc >= T.JUDGE_MPH else "(きれいに出ても届かない)") for L, vc, th in short))

    print("\n=== 2. 指針のグリップをそのまま使った場合(D-014、D-015 の根拠)===")
    rows = [
        ("古代 横0.45/縦0.45、最終直線だけ硬い(指針のまま)", 0.45, 0.45, ("J",)),
        ("古代 横0.60/縦0.45、最終直線だけ硬い(D-015 だけ)", 0.60, 0.45, ("J",)),
        ("古代 横0.60/縦0.45、滑走路3区間(D-014 + D-015。今の決まり)", 0.60, 0.45, T.FINISH),
        ("1970-80年代 横0.80/縦0.80(今の決まり)", 0.80, 0.80, T.FINISH),
    ]
    for name, mla, mlo, fin in rows:
        t, vg, (fr, tb) = lap_and_free(mla, mlo, fin)
        print(f"  {name:<40} 理想の1周 {t:6.2f} 秒({t / 1.7778:4.1f} 小節)/ ゲート {vg:4.1f} mph / 出口直線でブレーキを踏むまで {fr:5.1f} m"
              + (f"({tb:.1f} 秒)" if tb is not None else ""))

    print("\n=== 3. 0→60 mph(1970-80年代)===")
    print(f"  平地 {t_0_60(0.80):.2f} 秒 / 最終直線(0.6% の下り)では {t_0_60(0.80, T.DZ['J'] / T.V['J']):.2f} 秒")
    v = 80 * MPH; t = 0.0; dt = 1 / 2000
    while v < T.V88:
        v += T.accel(v, T.CAR["vtop"], 1.0, 0.80, T.DZ["J"] / T.V["J"]) * dt; t += dt
    print(f"  80 → 88 mph(最終直線、単独): {t:.2f} 秒({t / 1.7778:.2f} 小節)")
    print(f"  88 mph での加速: {T.accel(T.V88, T.CAR['vtop'], 1.0, 0.80, 0.0):.2f} m/s2(0.1 の値では {old_design(lambda: T.accel(T.V88, T.CAR['vtop'], 1.0, 0.80, 0.0)):.2f})")

    print("\n=== 4. 超未来の最高速を上げた場合 ===")
    for vm in (1.00, 1.05, 1.10, 1.20):
        prof, t, v = T.steady_lap(PTS, 1.20, 1.20, vm)
        x88 = next((q["s"] - J0 for q in prof if q["id"] == "J" and q["v"] >= T.V88), None)
        pct = "届かない" if x88 is None else f"最終直線の {x88 / JLEN * 100:.0f}% 地点"
        print(f"  最高速 ×{vm:.2f}: 1周 {t:.2f} 秒 / 88 mph に届くのは {pct} / ゲート {v / MPH:.1f} mph / 入口で止まっても届くか: "
              + ("届く" if T.final_straight(0.0, 1.20, vtop_mul=vm)[0] >= T.V88 else "届かない"))

    print("\n=== 5. 理想走行に入れていない操作の効き ===")
    base80 = T.steady_lap(PTS, 0.80, 0.80)[1]
    d1 = T.steady_lap(PTS, 0.80, 0.80, static_mul=lambda p: 1.04 if p["id"] in T.DRIFT_IDS else 1.0)[1]
    d2 = T.steady_lap(PTS, 0.80, 0.80, static_mul=lambda p: 0.95 if p["id"] in ("E2", "E4", "E6") else 1.0)[1]
    print(f"  1970-80年代の理想走行 {base80:.2f} 秒")
    print(f"  ドリフトを、効くコーナー {'・'.join(T.DRIFT_IDS)}(半径 36 m 以下)すべてで決める(限界速度 +4%): {d1:.2f} 秒({d1 - base80:+.2f})")
    print(f"  尾根の3コーナー(半径 75 m 以上)でドリフトしてしまう(限界速度 −5%): {d2:.2f} 秒({d2 - base80:+.2f})")
    f0 = T.steady_lap(PTS, 1.20, 1.20)[1]
    f1 = T.steady_lap(PTS, 1.20, 1.20, static_mul=lambda p: 1.15 if p["id"] == "D" else 1.0)[1]
    print(f"  超未来の理想走行 {f0:.2f} 秒 / 切り通しの筒で壁を使う(限界速度 +15%): {f1:.2f} 秒({f1 - f0:+.2f})")

    print("\n=== 6. 補助「やさしい」の自動ブレーキ(コーナーは限界の 95%、ブレーキは 80% の強さで間に合うように早めに踏む)===")
    for eid, name, mla, mlo, vm in T.ERAS:
        if eid not in ("ancient", "y1980", "farfut"):
            continue
        t0 = T.steady_lap(PTS, mla, mlo, vm)[1]
        info = {}
        prof, t1, vend = T.lap_profile(PTS, mla, mlo, vm, v_start=T.V88, static_mul=lambda p: 0.95, brake_mul=0.80, info=info)
        vI = [q for q in prof if q["id"] == "J"][0]["v"]
        tA = next((q["t"] for q, q2 in zip(prof, prof[1:]) if q["id"] == "A" and q2["v"] < q["v"] - 1e-9), None)
        print(f"  {name:<22} 理想 {t0:.2f} 秒 → 自動ブレーキ {t1:.2f} 秒({(t1 / t0 - 1) * 100:+.1f}%)/ すり鉢の出口 {vI / MPH:.1f} mph / ゲート {vend / MPH:.1f} mph"
              f" / 出口直線で踏み始めるのはドロップの {tA:.1f} 秒後 / 限界を超えた回数 {info['over']}")

    print("\n=== 7. 復帰と走り出しの比べ(平らな直線、1970-80年代。数字は、その秒に進んでいる距離 m)===")
    a = run_from(0.0, 0.0); b = run_from(30 * MPH, 2.0); c = run_from(30 * MPH, 1.5)
    print("  秒        止まった状態から走り出す   復帰(2.0秒の暗転のあと 30 mph)  参考: 1.5秒の暗転のあと 30 mph")
    for m in (3.0, 4.0, 6.0, 8.0):
        print(f"  {m:3.0f}        {a[m][0]:6.1f} m                  {b[m][0]:6.1f} m({b[m][0] - a[m][0]:+.1f})              {c[m][0]:6.1f} m({c[m][0] - a[m][0]:+.1f})")
    print("  → 暗転が 2.0 秒なら、復帰は止まった状態から走り出すより常に後ろ。1.5 秒だと途中から前に出る(抜け道になる)")

    print("\n=== 8. 列の主のラインに合わせる代償の、幾何からの見積もり(仮説。試遊で測るまで分からない)===")
    print("  考え方: 自車は主のラインから 2.0 m 以内なら自由に走れる。自分の走りたいラインが主のラインから 2.0 m を超えて離れる所でだけ、遅くなる")
    print("  式: コーナーを外→内→外で抜ける弧の半径 R_line = (R_out − R_in × cos(θ/2)) / (1 − cos(θ/2))")
    print("      R_in = 半径 − 幅/2 + 1.0、R_out = 半径 + 幅/2 − 1.0(1.0 m は車の半幅と余裕)。内側へ δ m 寄れないと R_in が δ 増える。速度は √R_line に比例")
    prof80, lap80, _ = T.steady_lap(PTS, 0.80, 0.80)
    tsec = {}
    for q, q2 in zip(prof80, prof80[1:] + [dict(t=lap80)]):
        tsec[q["id"]] = tsec.get(q["id"], 0.0) + (q2["t"] - q["t"])
    tight, wsum, t_tight, t_all = [], 0.0, 0.0, 0.0
    print("  コーナー      角度  半径  幅   弧の半径   1 m 寄れないときの速度の落ち   通過秒")
    for c_ in O:
        if c_["kind"] == 'S':
            continue
        th = math.radians(c_["ang"]) / 2
        r_in, r_out = c_["R"] - c_["w"] / 2 + 1.0, c_["R"] + c_["w"] / 2 - 1.0
        r_line = (r_out - r_in * math.cos(th)) / (1 - math.cos(th))
        drop = 1 - math.sqrt((r_line - math.cos(th) / (1 - math.cos(th))) / r_line)
        ridge = c_["id"] in ("E2", "E4", "E6")
        t_all += tsec[c_["id"]]
        if not ridge:
            wsum += drop * tsec[c_["id"]]; t_tight += tsec[c_["id"]]
        print(f"  {c_['id']:<3} {c_['name']:<8} {c_['ang']:4.0f}  {c_['R']:4.0f}  {c_['w']:3.0f}   {r_line:6.1f} m   "
              + ("数えない(弧がゆるく、1 m 寄れなくても全開で抜けられる)" if ridge else f"{drop * 100:4.1f} %") + f"          {tsec[c_['id']]:.2f}")
    per_m = wsum / t_all
    print(f"  尾根を除くコーナー {t_tight:.1f} 秒での平均 {wsum / t_tight * 100:.1f} %/m。コーナー全体 {t_all:.1f} 秒にならすと {per_m * 100:.1f} %/m")
    solo = B.best_race(B.NONE)["total"]
    c0 = solo - B.best_race("CCCC")["total"]; c1 = solo - B.best_race("CCCC", line_loss=0.01)["total"]
    s0 = solo - B.best_race("SSSS")["total"]
    per_pct = c0 - c1
    print(f"  収支の計算では、代償 1% で5周 {per_pct:.2f} 秒。全部連結 {c0:+.2f} / 全部弾く {s0:+.2f}(balance.py)")
    for d in (0.5, 1.0, 1.5, 2.0):
        loss = d * per_m * 100 * per_pct
        print(f"  ずれが帯(2.0 m)を {d:.1f} m 超える: 代償 約 {d * per_m * 100:.1f}% → 5周で約 {loss:.1f} 秒の損 → 全部連結は {c0 - loss:+.1f}")
    print(f"  全部連結が全部弾くと並ぶのは、ずれが帯を約 {(c0 - s0) / per_pct / (per_m * 100):.1f} m 超えたとき。単独(過去車に関わらない走り)と並ぶのは約 {c0 / per_pct / (per_m * 100):.1f} m 超えたとき")

    print("\n=== 9. 全部連結の得の内訳(1970-80年代、5周。代償 0%)===")
    base = B.simulate(B.NONE, use_nitro=False)["lap"]
    link = B.best_race("CCCC")
    link_no_nitro = B.race("CCCC", use_nitro=False)
    slip = base * 5 - link_no_nitro["total"]
    nitro = base * 5 - link["total"] - slip
    seed = base * 5 - solo
    print(f"  過去車がいない・ニトロなしの5周 {base * 5:.2f} 秒 / 開始時の1本だけを使う5周 {solo:.2f} 秒(開始時の1本の得 {seed:.2f} 秒)")
    print(f"  全部連結・ニトロなし 5周 {link_no_nitro['total']:.2f} 秒 → スリップだけの得 {slip:.2f} 秒(1周 {slip / 5:.2f} 秒)")
    print(f"  全部連結 5周 {link['total']:.2f} 秒(ニトロ {link['used']} 本)→ ニトロの得 {nitro:.2f} 秒 = 1本あたり {nitro / link['used']:.3f} 秒")
    print(f"  単独との差 = {slip:.2f} + {nitro:.2f} − {seed:.2f} = {slip + nitro - seed:.2f} 秒(1周あたり {(slip + nitro - seed) / 5:.2f} 秒)")

    print("\n=== 10. #4 の1レースの差(時代の並びごと。マイナスが速い)と、並びの数 ===")
    car4 = C.CARS[1]
    d = {}
    for era in T.ERAS:
        d[era[0]] = C.lap(car4, era)[0] - C.lap(C.CARS[0], era)[0]
    print("  1周の差: " + " / ".join(f"{k} {v:+.2f}" for k, v in d.items()))
    v10 = sum(d[k] for k in ("y1980", "ancient", "medieval", "modern", "farfut"))
    print(f"  1.0 の5時代(80年代・古代・中世・現代・超未来): {v10:+.2f} 秒")
    v4 = d["y1980"] + d["ancient"] * 2 + d["modern"] + d["farfut"]
    print(f"  4時代になったときの並び(80年代 → 古代 → 現代 → 古代 → 超未来): {v4:+.2f} 秒")
    mids = [k for k in d if k not in ("y1980", "farfut")]
    tots = []
    for m in itertools.permutations(mids, 3):
        if m[0] in ("modern", "nearfut"):       # 80年代の次に現代と近未来は置かない
            continue
        tots.append(d["y1980"] + d["farfut"] + sum(d[k] for k in m))
    print(f"  7時代の並び {len(tots)} 通り: {min(tots):+.2f} 〜 {max(tots):+.2f} 秒")
    lineup5 = [m for m in itertools.permutations(("ancient", "medieval", "modern"), 3) if m[0] != "modern"]
    print(f"  1.0(5時代)の並び {len(lineup5)} 通り / 4時代になったときは 1 通り / MVP(2時代)は交互の 1 通り")
    par = {e[0]: T.steady_lap(PTS, e[2], e[3], e[4])[1] * 1.05 for e in T.ERAS}
    sums = [par["y1980"] + par["farfut"] + sum(par[k] for k in m) for m in itertools.permutations(mids, 3) if m[0] not in ("modern", "nearfut")]
    print(f"  並びによる「目安タイムの5周の合計」の幅(7時代): {min(sums):.1f} 〜 {max(sums):.1f} 秒(差 {max(sums) - min(sums):.1f} 秒)。並びが違うレースどうしを合計タイムで比べない理由")

    print("\n=== 11. 1周の長さを変えたとき(コースの長さを決めた理由の表)===")
    v_avg = TOTAL / lap80
    print(f"  今の車の平均速度 {v_avg:.1f} m/s({v_avg / MPH:.1f} mph。1970-80年代の理想走行)。時間 = 長さ ÷ 平均速度、小節 = 時間 ÷ 1.778 秒、データ = 時間 × 毎秒20回 × 23 バイト")
    for km in (TOTAL / 1000, 2.2, 5.8, 20.8):
        t = km * 1000 / v_avg
        print(f"  {km:5.2f} km: 1周 {t:6.1f} 秒({t / 60:4.1f} 分)/ 5周 {t * 5 / 60:5.1f} 分 / {t / 1.7778:5.1f} 小節 / 走行データ {t * 20 * 23 / 1000:5.1f} KB / 7時代で作る道 {km * 7:5.1f} km")
    print(f"  2.2 km を 57 秒で回るのに要る平均速度: {2200 / 57 / MPH:.0f} mph")
    kb = lap80 * 20 * 23 / 1000
    ideal_sum = sum(T.steady_lap(PTS, e[2], e[3], e[4])[1] for e in T.ERAS)
    print(f"  1レース(5周)の走行データ: {kb:.1f} KB × 5 = {kb * 5:.0f} KB / 端末に保存する走り(時代ごとに 3 本 × 7時代。理想走行の長さで数える): {ideal_sum * 3 * 20 * 23 / 1000:.0f} KB")
