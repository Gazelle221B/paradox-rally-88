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
POINT_BYTES = 12                                   # 走行データの1回ぶん(docs/tech/platform.md の「走行データの形式」)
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


def run_dist(v0, wait, mu, grade, dist=80.0):
    """勾配 grade の直線。wait 秒は動けず、そのあと v0(m/s)から全開。dist m 先に着くまでの秒を返す。"""
    v, x, t, dt = v0, 0.0, 0.0, 1 / 2000
    while x < dist:
        if t >= wait:
            v += T.accel(v, T.CAR["vtop"], 1.0, mu, grade) * dt
            x += v * dt
        t += dt
    return t


def brake_skip(mla, mlo, vm):
    """理想走行のブレーキの区間ごとに、踏まずに全開で同じ距離を走ったら何秒浮くかを数え、いちばん大きいものを返す。
    戻り値: (浮く秒, 始まりの区間, 終わりの区間, 踏み始めの mph, 踏み終わりの mph)"""
    prof, _, _ = T.steady_lap(PTS, mla, mlo, vm)
    la, lo = T.grips(PTS, mla, mlo)
    best, k, n = None, 0, len(prof)
    while k < n - 1:
        if prof[k + 1]["v"] < prof[k]["v"] - 1e-9:
            j = k
            while j < n - 1 and prof[j + 1]["v"] < prof[j]["v"] - 1e-9:
                j += 1
            v, t = prof[k]["v"], 0.0
            for q in range(k, j):
                acc = T.accel(v, T.CAR["vtop"] * vm, 1.0, lo[q], PTS[q]["grade"])
                vn = math.sqrt(max(v * v + 2 * acc * PTS[q]["ds"], 1.0))
                t += PTS[q]["ds"] / ((v + vn) / 2)
                v = vn
            saved = prof[j]["t"] - prof[k]["t"] - t
            if best is None or saved > best[0]:
                best = (saved, prof[k]["id"], prof[j]["id"], prof[k]["v"] / MPH, prof[j]["v"] / MPH)
            k = j
        else:
            k += 1
    return best


def first(tr, i, state, start=0):
    """記録 tr の中で、i 台目(0 始まり)が、start 回め以降ではじめて state になった回。"""
    return next((q[0] for q in tr if q[0] >= start and q[4][i][0] == state), None)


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


SCENES = None                                      # リストにすると、scene が場面ごとの記録を足す(trace.py)


def scene(name, plan, **kw):
    """12・13・15 の場面を1つ回す。name は、書き出すファイルの名前になるので変えない。"""
    if SCENES is None:
        return B.simulate(plan, **kw)
    record = []
    r = B.simulate(plan, record=record, **kw)
    SCENES.append((name, kw, record))
    return r


def check_12():
    print("\n=== 12. 狙った過去車とミス地点(規則: 消えるのは、位置がミス地点以上で、一度は届いたことがある過去車。1回の中では「消える → 接触」の順)===")
    tr = []
    scene("12a-probe", "-...", bars0=1.0, script={}, trace=tr)
    A = first(tr, 0, 'pass')
    f = A + 30
    tr = []
    scene("12a-clean", "-...", bars0=1.0, script={f: 'nitro'}, trace=tr)
    Tc = first(tr, 0, 'gone')
    p_prev, p_c = tr[Tc - 1][4][0][1], tr[Tc][4][0][1]
    print(f"  (a) 届いたあとの過去車を狙う: 1台目は {tr[A][1]:.1f} m で届く(見送る)。その {f - A} 回後、{tr[f - 1][4][0][1] - tr[f - 1][1]:.2f} m 先にいる所でニトロを押す")
    print(f"      クリーンなら、押した回から {Tc - f} 回後({(Tc - f) / B.HZ:.2f} 秒後)に当たる。その回の過去車の位置 {p_c:.3f} m(1つ前の回は {p_prev:.3f} m)")
    for key, label, m, want in (("prev", "1つ前の回の位置ちょうど", p_prev, 0), ("before", "直前(当たる回の位置の 1 mm 手前)", p_c - 0.001, 0),
                           ("exact", "同時(当たる回の位置ちょうど)", p_c, 0), ("after", "直後(当たる回の位置の 1 mm 先)", p_c + 0.001, 1)):
        tr2 = []
        r = scene(f"12a-miss-{key}", "-...", bars0=1.0, script={f: 'nitro'}, miss=[m, None, None, None], trace=tr2)
        gone = first(tr2, 0, 'gone')
        assert r["smashes"] == want and gone == (Tc - 1 if m == p_prev else Tc)
        print(f"      ミス地点が {label:<22}: {'スマッシュ(+1.00 本)' if r['smashes'] else '当たる前に消える(1.00 本を失う)'}。消えたのは、押した回から {gone - f} 回後")
    lg = []
    scene("12b-clean", "S...", bars0=1.0, log=lg)
    aim = next(q for q in lg if "狙う" in q[3]); hit = next(q for q in lg if "スマッシュ" in q[3])
    hit_pos = float(hit[3].split("位置 ")[1].split(" m")[0])
    print(f"  (b) 届く前の過去車を狙う: 1台目を {aim[1]:.1f} m で狙い({aim[3].split('(')[1].split('。')[0]})、{hit[1]:.1f} m で当たる(過去車の位置 {hit_pos:.1f} m)")
    for key, m in (("318", 318.0), ("near", hit_pos - 5.0), ("20", 20.0)):
        r = scene(f"12b-miss-{key}", "S...", bars0=1.0, miss=[m, None, None, None])
        assert r["smashes"] == 1 and r["lost"] == 0.0
        print(f"      ミス地点 {m:6.1f} m: スマッシュ {r['smashes']} 回(届く前の過去車は、ミス地点では消えない)")
    for m in (600.0, 20.0):
        tr2, lg = [], []
        r = scene(f"12c-miss-{m:.0f}", "C...", bars0=0.0, use_nitro=False, miss=[m, None, None, None], trace=tr2, log=lg)
        a_, g_ = first(tr2, 0, 'wait'), first(tr2, 0, 'gone')
        ev = next(q for q in lg if "消える" in q[3])
        print(f"  (c) 連ねる作戦で、ミス地点 {m:.0f} m: 届いた回から {g_ - a_} 回後に消える(自車 {ev[1]:.1f} m。{ev[3].split('(')[1].rstrip(')')})。連結 {r['links']} 回")
        assert (r["links"], g_ - a_) == ((0, 1) if m == 20.0 else (1, g_ - a_))
    rel = ("E4", "E5", "E6", "F") + B.DROP
    tr = []
    scene("12d-break", "CCCC", bars0=1.0, release=rel, after="lose", script={}, trace=tr)
    Bk = next(i for i in range(1, len(tr)) if tr[i][3] == 0 and tr[i - 1][3] > 0)
    f = Bk - 20
    d0 = tr[f - 1][4][3][1] - (tr[f - 1][1] + tr[f - 1][3] * B.P["GAP"])
    tr2 = []
    r = scene("12d-aim-break", "CCCC", bars0=1.0, release=rel, after="lose", script={f: 'nitro'}, trace=tr2)
    Bk2 = next(i for i in range(1, len(tr2)) if tr2[i][3] == 0 and tr2[i - 1][3] > 0)
    Th = first(tr2, 3, 'gone')
    d1 = tr2[Bk2][4][3][1] - tr2[Bk2][1]
    assert r["smashes"] == 1 and f < Bk2 < Th and (Th - f) > B.NITRO_N and tr2[Bk2][4][3][0] == 'tgt'
    print(f"  (d) 狙ったあとに列が切れる: 3台を連ねたまま、列の先頭の {d0:.1f} m 先にいる 4台目を狙う。その {Bk2 - f} 回後に、帯から外れていた列が切れる")
    print(f"      狙いは解けない。当たる相手が列の先頭から自車に替わり、距離は {d1:.1f} m になる。押した回から {Th - f} 回後({(Th - f) / B.HZ:.2f} 秒後。ニトロの {B.NITRO_N} 回より長い)に自車に当たり、スマッシュ {r['smashes']} 回")


def check_13():
    print("\n=== 13. 1回の更新の順序(入力 → 自車 → ゲート → 過去車を動かす → 消える → 接触 → 列が切れる → 届く・待つ・連結 → エネルギー)===")
    tr = []
    r = scene("13a-drain", "C...", bars0=0.0, use_nitro=False, trace=tr)
    A, L = first(tr, 0, 'wait'), first(tr, 0, 'link')
    assert L - A == B.ticks(B.P["LINK_T"]) == 27
    given = 1.0 - tr[L + 600][4][0][3]
    expect = 600 * B.DT / B.P["DRAIN"]
    empty = next(q[0] for q in tr if q[0] > L and q[4][0][3] < 1e-9)
    assert tr[L][4][0][3] == 1.0 and abs(given - expect) < 1e-9 and abs(tr[L + 600][5] - given) < 1e-9 and empty - L == 1800 and abs(r["bars"] - 1.0) < 1e-9
    print(f"  (a) 待ち時間: 1台目は {A} 回めに届き({tr[A][1]:.2f} m)、{L} 回めに連結する({tr[L][1]:.2f} m)。その差 {L - A} 回 = {(L - A) / B.HZ:.3f} 秒(0.44 秒以上になる最初の回)")
    print(f"      エネルギー: 連結した回には渡さない(残り {tr[L][4][0][3]:.4f} 本)。次の回から 1 回に 1/1800 本。600 回後までに渡した量 {given:.5f} 本(式 600 ÷ 60 ÷ 30 = {expect:.5f})、"
          f"ゲージ {tr[L + 600][5]:.5f} 本。渡し終えるのは連結の {empty - L} 回後(30.0 秒)")
    r1 = scene("13b-press-on-link", "C...", bars0=1.0, script={L: 'nitro'})
    r2 = scene("13b-press-after-link", "C...", bars0=1.0, script={L + 1: 'nitro'})
    assert (r1["smashes"], r1["links"]) == (1, 0) and (r2["smashes"], r2["links"], r2["used"]) == (0, 1, 1)
    print(f"  (b) 入力は、前の回が終わった時点の状態で決まる: 連結する回({L} 回め)にニトロを押すと、まだ未連結なので狙いになる(スマッシュ {r1['smashes']} / 連結 {r1['links']})。")
    print(f"      次の回({L + 1} 回め)に押すと、もう連結しているので、ふつうのニトロになる(スマッシュ {r2['smashes']} / 連結 {r2['links']})")
    tr = []
    scene("13c-relink", "CCCC", bars0=1.0, release=B.DROP, after="relink", script={}, trace=tr)
    W2 = first(tr, 1, 'wait', start=first(tr, 0, 'behind'))
    base3 = first(tr, 2, 'link', start=W2)
    f = W2 + 5
    tr2 = []
    r = scene("13c-nitro-wait", "CCCC", bars0=1.0, release=B.DROP, after="relink", script={f: 'nitro'}, trace=tr2)
    L3 = first(tr2, 2, 'link', start=W2)
    assert L3 == f + B.NITRO_N - 1 + 27 and r["smashes"] == 1
    print(f"  (c) ニトロが効いている間は待ち時間を数えない: 落下で列が切れ、橋の入口で 2〜4台目が並び直す。ニトロなしなら、3台目は 2台目が並んだ回から {base3 - W2} 回後に連結する")
    print(f"      2台目が並んだ {f - W2} 回後にニトロを押すと(2台目が狙いになる)、3台目の連結は、押した回から {L3 - f} 回後({B.NITRO_N} 回のニトロが終わってから 27 回め)")


def check_15():
    print("\n=== 15. 過去車の位置の動き(位置は1台ごとに持つ値。1回の動きは状態ごとに1通りで、近づく速さに別の上限は要らない)===")
    G_, K_, TV = B.P["GAP"], B.P["KAPPA"], B.P["TARGET_V"]
    cases = (("15-relink", "全部連結(落下で切れ、橋から合わせ直す)", dict(plan="CCCC", release=B.DROP, after="relink")),
             ("15-cash", "全部連結(落下で切れたら弾く)", dict(plan="CCCC", release=B.DROP, after="cash")),
             ("15-smash", "全部弾く", dict(plan="SSSS", policy="登りと最終で弾く")),
             ("15-pass", "全部見送る", dict(plan="----")),
             ("15-miss-600", "全部連結(1台目が 600 m でミス)", dict(plan="CCCC", miss=[600.0, None, None, None])))
    print("  動き: 近づく・通過中 = 自車が進んだ分の 90% / 並ぶ = 自車と同じ / 狙い = 自車と同じ − 15 m/s / 連結 = 自車の前方 12 m × 順番 / 通り過ぎた・消えた = 動かない")
    for key, name, kw in cases:
        tr = []
        scene(key, bars0=1.0, trace=tr, **kw)
        checked, close, close_v, brake, brake_c = 0, 0.0, 0.0, 0.0, 0.0
        jump = {"連結した回": [], "列の順番が詰まった回": [], "現れ直した回": []}
        for a_, b_ in zip(tr, tr[1:]):
            dM = b_[1] - a_[1]
            # 連結中の過去車は、どの回の終わりでも、自車の前方 12、24、36、48 m に空きなく並ぶ
            for i_, s_ in enumerate(sorted(c_[1] for c_ in b_[4] if c_[0] == 'link')):
                assert abs(s_ - b_[1] - G_ * (i_ + 1)) < 1e-6, (name, b_[0], i_ + 1, s_ - b_[1])
            for (st0, s0, _, _), (st1, s1, _, _) in zip(a_[4], b_[4]):
                dd = s1 - s0
                if st1 == 'link':
                    order = (s1 - b_[1]) / G_
                    assert abs(order - round(order)) < 1e-6 and round(order) >= 1
                    if st0 != 'link':
                        jump["連結した回"].append(abs(dd - dM))
                    elif abs(dd - dM) > 1e-6:
                        jump["列の順番が詰まった回"].append(abs(dd - dM))
                    checked += 1
                    continue
                if st0 == 'behind' and st1 == 'app':
                    jump["現れ直した回"].append(s1 - b_[1])
                    checked += 1
                    continue
                rule = {'app': (1 - K_) * dM, 'pass': (1 - K_) * dM, 'wait': dM, 'link': dM, 'tgt': dM - TV * B.DT, 'behind': 0.0, 'gone': 0.0}
                wants = [rule[st0]] + ([rule['tgt']] if st1 in ('tgt', 'gone') else [])
                assert min(abs(dd - w) for w in wants) < 1e-6, (name, a_[0], st0, st1, dd, wants)
                checked += 1
                if st0 in ('app', 'pass') and st1 in ('app', 'pass', 'wait', 'behind'):
                    c = (dM - dd) * B.HZ
                    if c > close:
                        close, close_v = c, b_[2]
                    dec = (a_[2] - b_[2]) * B.HZ
                    if dec > brake:
                        brake, brake_c = dec, c / b_[2] if b_[2] else 0.0
        assert close <= K_ * (close_v + 1.0) and abs(brake_c - K_) < 0.01
        txt = " / ".join(f"{k_} {len(v_)} 回(最大 {max(v_):.1f} m)" if k_ != "現れ直した回" else f"{k_} {len(v_)} 回(自車の {min(v_):.0f}〜{max(v_):.0f} m 前方)"
                         for k_, v_ in jump.items() if v_)
        print(f"  {name}: {checked} 個の動き(台 × 回)が、すべて上の決まりどおり。未連結の過去車が近づく速さは最大 {close:.2f} m/s(自車 {close_v / MPH:.0f} mph の {close / close_v * 100:.0f}%)。"
              f"いちばん強いブレーキ(減速 {brake:.1f} m/s2)の回でも、自車の速度の {brake_c * 100:.0f}%")
        print(f"      位置が跳ぶのは: {txt}")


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

    print("\n=== 7. 復帰の規則(全時代 × 登り・平地・下り。80 m 先に着くまでの秒)===")
    print("  今の規則: 戻ったときの速度 = 30 mph と「その周に進んだ距離の最大を、最後に更新したときの速度」の小さいほう。暗転は 2.0 秒")
    print("  0.2 の規則: 戻ったときの速度は必ず 30 mph(止まった状態から押しても、30 mph で走り出せた)")
    grades = (("登り", T.DZ["C"] / T.V["C"]), ("平地", 0.0), ("下り", T.DZ["G4"] / B.LEN["G4"]))
    print("  勾配: " + " / ".join(f"{n_} {g_ * 100:+.1f}%" for n_, g_ in grades) + "(登り直線と、落下の斜め直線の値)")
    print("  止まった状態から押す(最後に更新したときの速度は 0)。括弧は、走り出す場合との差。マイナスは復帰のほうが先に着く")
    holes_old = 0
    for eid, name, mla, mlo, vm in T.ERAS:
        cells = []
        for gname, gr in grades:
            a = run_dist(0.0, 0.0, mlo, gr); b = run_dist(0.0, 2.0, mlo, gr); c = run_dist(30 * MPH, 2.0, mlo, gr)
            holes_old += c < a
            cells.append(f"{gname} 走り出す {a:.2f} / 今の規則 {b:.2f}({b - a:+.2f})/ 0.2 の規則 {c:.2f}({c - a:+.2f})")
        print(f"  {name:<22} " + " | ".join(cells))
    print(f"  → 0.2 の規則では、21 通りのうち {holes_old} 通りで復帰のほうが先に着いた。今の規則では、どこでも暗転の 2.00 秒ぶん遅い")
    print("  走っている途中で押す(その地点を v mph で通った回に押す)。そのまま走る場合より何秒遅く着くか(7時代 × 3勾配の幅)")
    worst_new, n_case = None, 0
    for vp in (10, 20, 30, 45, 60, 88):
        diffs = []
        for eid, name, mla, mlo, vm in T.ERAS:
            for gname, gr in grades:
                diffs.append(run_dist(min(30.0, vp) * MPH, 2.0, mlo, gr) - run_dist(vp * MPH, 0.0, mlo, gr)); n_case += 1
        worst_new = min(diffs) if worst_new is None else min(worst_new, min(diffs))
        print(f"    {vp:2d} mph で通った: {min(diffs):+.2f} 〜 {max(diffs):+.2f} 秒")
    assert worst_new >= 2.0 - 1e-6
    print(f"  → {n_case} 通りのどれでも、復帰は 2.00 秒以上遅い(最小 {worst_new:+.2f} 秒)。復帰が先に着く場合は 0 通り")
    print("  ブレーキを踏まずにコーナーへ入り、ぶつかって戻る走り(クラッシュの暗転は 1.5 秒。戻ったときの速度は 30 mph 以下)")
    margin = None
    for eid, name, mla, mlo, vm in T.ERAS:
        sv, ia, ib, va, vb = brake_skip(mla, mlo, vm)
        margin = 1.5 - sv if margin is None else min(margin, 1.5 - sv)
        print(f"    {name:<22} 踏まずに浮く時間がいちばん大きいブレーキ: {ia} → {ib}({va:.1f} → {vb:.1f} mph)で {sv:.2f} 秒。暗転より {1.5 - sv:.2f} 秒短い")
    assert margin > 0
    print(f"  → どの時代でも、踏まずにぶつかると、踏んで曲がるより {margin:.2f} 秒以上遅い")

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
    print(f"  今の車の平均速度 {v_avg:.1f} m/s({v_avg / MPH:.1f} mph。1970-80年代の理想走行)。時間 = 長さ ÷ 平均速度、小節 = 時間 ÷ 1.778 秒、データ = 時間 × 毎秒20回 × {POINT_BYTES} バイト")
    for km in (TOTAL / 1000, 2.2, 5.8, 20.8):
        t = km * 1000 / v_avg
        print(f"  {km:5.2f} km: 1周 {t:6.1f} 秒({t / 60:4.1f} 分)/ 5周 {t * 5 / 60:5.1f} 分 / {t / 1.7778:5.1f} 小節 / 走行データ {t * 20 * POINT_BYTES / 1000:5.1f} KB / 7時代で作る道 {km * 7:5.1f} km")
    print(f"  2.2 km を 57 秒で回るのに要る平均速度: {2200 / 57 / MPH:.0f} mph")
    kb = lap80 * 20 * POINT_BYTES / 1000
    ideal_sum = sum(T.steady_lap(PTS, e[2], e[3], e[4])[1] for e in T.ERAS)
    print(f"  1レース(5周)の走行データ: {kb:.1f} KB × 5 = {kb * 5:.0f} KB / 端末に保存する走り(時代ごとに 4 本 × 7時代 = 自己ベスト 1 本 + 先客用 3 本。理想走行の長さで数える): {ideal_sum * 4 * 20 * POINT_BYTES / 1000:.0f} KB")

    check_12()
    check_13()

    print("\n=== 14. 刻みによる違い(収支の検算とゲームは毎秒 60 回。コースの区間表は 1 m 刻み)===")
    worst = 0.0
    cells = []
    for eid, name, mla, mlo, vm in T.ERAS:
        t1 = T.steady_lap(PTS, mla, mlo, vm)[1]
        t60 = B.simulate(B.NONE, era=(mla, mlo, vm), use_nitro=False)["lap"]
        worst = max(worst, abs(t60 - t1))
        cells.append(f"{name.split('(')[0]} {t1:.2f} → {t60:.2f}({t60 - t1:+.3f})")
    print("  過去車がいない・ニトロなしの1周(1 m 刻み → 毎秒 60 回): " + " / ".join(cells))
    print(f"  → 差は最大 {worst:.3f} 秒。区間表と理想ラップ(1 m 刻み)と、収支の表(毎秒 60 回)は、この差の分だけずれる")
    rows = (("単独", B.NONE), ("全部弾く", "SSSS"), ("全部連結(最後まで)", "CCCC"))
    r60 = {n_: B.best_race(pl)["total"] for n_, pl in rows}
    B.set_hz(240)
    try:
        r240 = {n_: B.best_race(pl)["total"] for n_, pl in rows}
    finally:
        B.set_hz(60)
    print("  5周の合計(1970-80年代。毎秒 60 回 → 毎秒 240 回): " + " / ".join(f"{n_} {r60[n_]:.2f} → {r240[n_]:.2f}" for n_, _ in rows))
    print("  単独との差: " + " / ".join(f"{n_} {r60['単独'] - r60[n_]:+.2f} → {r240['単独'] - r240[n_]:+.2f}" for n_, _ in rows[1:])
          + "(毎秒 240 回では、連結の待ちは 106 回 = 0.442 秒、ニトロは 427 回 = 1.779 秒)")

    check_15()
