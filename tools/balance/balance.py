# -*- coding: utf-8 -*-
"""PARADOX RALLY 88: 収支の検算。
連結(トレイン)・スマッシュ・単独走行で「何秒の得か」を、track.py の骨格の上で数える。
実行: py balance.py
数値はすべて仮。規則は決定ファイル(fable-decisions.md)3章に対応する。

規則の要点
- 過去車は1周に4台。1台ごとにニトロ1本ぶんのエネルギーを持つ
- 連結: 連結中の過去車は、1台あたり DRAIN 秒かけてエネルギーをゲージへ渡す(合計1本)。連結数に応じて速度と加速が上がる
- スマッシュ: ニトロを焚いて、まだ連結していない過去車に当てる。残っているエネルギー × PREMIUM がゲージへ入り、その過去車はこの周から消える
- ゲージは3本まで。あふれた分は捨てる。レース開始時に1本持っている
- ニトロ1本 = 1.78 秒のあいだ、最高速 +20%・加速 +50%
"""
import track as T

MPH = T.MPH
X, Y, O, PTS, TOTAL = T.build()
IDS = [c["id"] for c in O]
S0 = {c["id"]: sum(k["L"] for k in O[:i]) for i, c in enumerate(O)}

P = dict(
    SLIP={0: 0.00, 1: 0.02, 2: 0.04, 3: 0.08, 4: 0.10},   # 連結数ごとの速度と加速の上乗せ
    DRAIN=30.0,                                           # 1台のエネルギーを渡し終えるまでの秒(約半周)
    PREMIUM=1.25,                                         # スマッシュで得る量の倍率
    NITRO_T=1.78, NITRO_V=1.20, NITRO_A=1.50,
    GAUGE_MAX=3.0, SEED=1.0,
    SMASH_DV=2.0,                                         # ニトロなしのスマッシュの減速 m/s(ニトロ中は 0)
    ARRIVE=[8.5, 11.0, 18.5, 22.5],                       # 過去車が連結距離に届く時刻(秒)。前の2台は登り直線、後ろの2台は尾根
    RELINK=2.0,                                           # 列が切れてから連結し直せるまでの秒
    REAPPEAR=10.0,                                        # 切れた過去車が前に現れ直して、もう一度届くまでの秒
)
NITRO_ON = ("C", "H", "J")                                # ニトロを使う直線
QUOTA = {"C": 1, "H": 1, "J": 2}                          # 1周に、その直線で使う本数(スマッシュのために焚く分は別)
KEEP = {"H": 1}                                           # その直線で使ったあとに残しておく本数(橋では最終直線の分を1本残す)

def smash_time_loss(v=30.0, dv=None):
    """ニトロなしで当てたとき。速度 v で dv 失い、加速で取り戻すまでの遅れ = dv * t_rec / 2 / v。"""
    dv = P["SMASH_DV"] if dv is None else dv
    a = T.CAR["a0"] * (1 - (v / T.CAR["vtop"]) ** 2)
    t_rec = dv / a
    return (dv * t_rec / 2) / v, a, t_rec

def simulate(plan, bars0=0.0, era=(0.80, 0.80, 1.0), line_loss=0.0, break_at=None, after_break="relink",
             release=(), n_fixed=None, nitro_on=NITRO_ON, use_nitro=True, reserve=None, free=False):
    """1周を走る。
    plan: 4台それぞれを 'C'(連結) / 'S'(スマッシュ。見送って、次のニトロ向きの直線で弾く) / 'X'(スマッシュ。届いた場所ですぐ弾く) / '-'(見送る) で並べた文字列
    line_loss: 連結中、コーナーの限界速度を何割落とすか(過去のラインに合わせる代償)
    break_at: この時刻に列が切れる。after_break = 'relink'(現れ直した過去車に付き直す) / 'cash'(弾いて残りを回収) / 'lose'(何もしない)
    release: この区間では自分から列を離れる。出たあと RELINK 秒で付き直す
    n_fixed: 連結数を1周固定する(式の確認用。エネルギーは動かさない)
    reserve: スマッシュ用に残しておく本数。None なら、スマッシュを使う作戦のとき 1
    free: True なら、直線ごとの本数の決まり(QUOTA, KEEP)を無視して、あるだけ使う(1本の価値を測るとき用)
    """
    n_g = len(P["ARRIVE"])
    if reserve is None:
        reserve = 1.0 if ('S' in plan or 'X' in plan or (break_at is not None and after_break == "cash")) else 0.0
    st = dict(bars=bars0, nit=0.0, used=0, idx=0, last_t=0.0, smashes=0, wasted=0.0, linked_t=0.0, od_t=0.0,
              energy=[1.0] * n_g, state=['wait'] * n_g, back=[0.0] * n_g, broken=False, rel_until=-1.0, n_gate=0, cur_n=0, fired={})

    def add(x):
        room = P["GAUGE_MAX"] - st["bars"]
        st["wasted"] += max(0.0, x - room)
        st["bars"] += min(x, room)

    def boost(p, t, v):
        dt = t - st["last_t"]; st["last_t"] = t
        while st["idx"] < n_g and t >= P["ARRIVE"][st["idx"]]:
            i = st["idx"]; act = plan[i] if i < len(plan) else '-'
            st["state"][i] = {'C': 'link', 'S': 'hunt', 'X': 'now'}.get(act, 'gone')
            st["idx"] += 1
        # 'X': 届いた場所ですぐ弾く。ニトロが効いている間に届いたら同じ1本で弾く。焚けなければ連結する
        for i in range(n_g):
            if st["state"][i] == 'now':
                if use_nitro and (st["nit"] > 0 or st["bars"] >= 1):
                    if st["nit"] <= 0:
                        st["bars"] -= 1; st["nit"] = P["NITRO_T"] + dt; st["used"] += 1
                    add(st["energy"][i] * P["PREMIUM"]); st["energy"][i] = 0.0; st["state"][i] = 'gone'; st["smashes"] += 1
                else:
                    st["state"][i] = 'link'
        if break_at is not None and not st["broken"] and t >= break_at:
            st["broken"] = True
            for i in range(n_g):
                if st["state"][i] == 'link':
                    if after_break == "cash":
                        st["state"][i] = 'hunt'
                    elif after_break == "relink":
                        st["state"][i] = 'back'; st["back"][i] = t + P["REAPPEAR"]
                    else:
                        st["state"][i] = 'gone'
        for i in range(n_g):
            if st["state"][i] == 'back' and t >= st["back"][i]:
                st["state"][i] = 'link'
        if p["id"] in release:
            st["rel_until"] = t + P["RELINK"]
        linked = [i for i in range(n_g) if st["state"][i] == 'link']
        n = len(linked) if t >= st["rel_until"] else 0
        if n_fixed is not None:
            n = n_fixed
        else:
            for i in (linked if n > 0 else []):
                d = min(st["energy"][i], dt / P["DRAIN"])
                st["energy"][i] -= d; add(d)
        st["linked_t"] += dt if n > 0 else 0.0
        st["od_t"] += dt if n >= 3 else 0.0
        st["n_gate"] = n; st["cur_n"] = n
        st["nit"] = max(0.0, st["nit"] - dt)
        if use_nitro and st["nit"] <= 0 and st["bars"] >= 1 and p["id"] in nitro_on and p["R"] == 0:
            s_in = p["s"] - S0[p["id"]]; remain = O[p["i"]]["L"] - s_in
            if s_in >= 3 and remain >= 40:
                hunts = [i for i in range(n_g) if st["state"][i] == 'hunt']
                if hunts:                                   # ニトロを焚いて当てる
                    i = hunts[0]
                    st["bars"] -= 1; st["nit"] = P["NITRO_T"]; st["used"] += 1
                    add(st["energy"][i] * P["PREMIUM"]); st["energy"][i] = 0.0; st["state"][i] = 'gone'; st["smashes"] += 1
                else:                                       # ふつうのニトロ。価値の高い直線から使う
                    sid = p["id"]
                    ok = free or (st["fired"].get(sid, 0) < QUOTA.get(sid, 1) and st["bars"] - 1 >= reserve + KEEP.get(sid, 0))
                    if ok and st["bars"] - 1 >= (0 if free else reserve):
                        st["bars"] -= 1; st["nit"] = P["NITRO_T"]; st["used"] += 1
                        st["fired"][sid] = st["fired"].get(sid, 0) + 1
        # ゲージがあふれそうなら、落下の斜め直線(G4)でも1本使う(あふれさせるよりまし)
        if use_nitro and st["nit"] <= 0 and st["bars"] >= P["GAUGE_MAX"] - 0.05 and p["id"] == "G4" and nitro_on == NITRO_ON:
            s_in = p["s"] - S0[p["id"]]
            if 3 <= s_in <= 20:
                st["bars"] -= 1; st["nit"] = P["NITRO_T"]; st["used"] += 1
        sl = P["SLIP"][min(n, 4)]
        vm = am = 1 + sl
        if st["nit"] > 0:
            vm *= P["NITRO_V"]; am *= P["NITRO_A"]
        return vm, am

    def corner_mul(p, t):
        return 1.0 - line_loss if (st["cur_n"] > 0 and line_loss > 0) else 1.0

    prof, lap, vend = T.lap_profile(PTS, era[0], era[1], era[2], boost=boost, corner_mul=corner_mul, v_start=T.V88)
    return dict(lap=lap, gate=vend / MPH, used=st["used"], bars=st["bars"], linked=st["linked_t"], od=st["od_t"],
                n_gate=st["n_gate"], smashes=st["smashes"], wasted=st["wasted"], left=sum(st["energy"]))

def race(plan, laps=5, **kw):
    """5周。ゲージは周をまたいで持ち越す。開始時に SEED 本。"""
    bars, tot, used, od, wasted, sm = P["SEED"], 0.0, 0, 0.0, 0.0, 0
    for _ in range(laps):
        r = simulate(plan, bars0=bars, **kw)
        tot += r["lap"]; used += r["used"]; od += r["od"]; wasted += r["wasted"] + r["left"]; bars = r["bars"]; sm += r["smashes"]
    return dict(total=tot, used=used, od=od, wasted=wasted, smashes=sm, bars=bars)

if __name__ == "__main__":
    base = simulate("----", use_nitro=False)
    L0 = base["lap"]
    print("=== 0. 前提 ===")
    print(f"骨格 {TOTAL:.0f} m / 1970-80年代 / 単独・ニトロなしの1周 {L0:.2f} 秒 / ゲート {base['gate']:.1f} mph")
    loss, a, trec = smash_time_loss()
    print(f"ニトロなしの接触(プッシュ)で失う分: 30 m/s で {P['SMASH_DV']} m/s 失う → 加速 {a:.2f} m/s2 で {trec:.2f} 秒で戻る → {P['SMASH_DV']}×{trec:.2f}/2/30 = {loss:.3f} 秒")
    tsec = {}
    prof, _, _ = T.steady_lap(PTS, 0.8, 0.8)
    for q, q2 in zip(prof, prof[1:] + [dict(t=L0)]):
        tsec[q["id"]] = tsec.get(q["id"], 0.0) + (q2["t"] - q["t"])
    acc = 0.0
    where = []
    for sid in IDS:
        for k, at in enumerate(P["ARRIVE"]):
            if acc <= at < acc + tsec[sid]:
                where.append(f"{k + 1}台目 {at} 秒 = 区間 {sid}")
        acc += tsec[sid]
    print("過去車が届く場所: " + " / ".join(where))

    print("\n=== 1. ニトロ1本の価値(使う直線ごと) ===")
    print("概算の式: 39.3 m/s × 20% × 1.78 秒 = 14.0 m → 14.0 / 39.3 = 0.36 秒")
    nv = {}
    for sid in ("A", "C", "G4", "H", "J"):
        r = simulate("----", bars0=1.0, nitro_on=(sid,), reserve=0, free=True)
        nv[sid] = L0 - r["lap"]
        print(f"  {sid:<3} で1本: 1周 {r['lap']:.2f} 秒 → 得 {nv[sid]:+.2f} 秒(ゲート {r['gate']:.1f} mph)")
    for sid in ("C", "H", "J"):
        r = simulate("----", bars0=2.0, nitro_on=(sid,), reserve=0, free=True)
        print(f"  {sid} で2本続けて: 得 {L0 - r['lap']:+.2f} 秒(2本目は {L0 - r['lap'] - nv[sid]:+.2f} 秒)")
    r = simulate("----", bars0=3.0, reserve=0)
    NV = (L0 - r["lap"]) / r["used"]
    print(f"  3本を決まりどおり(C に1本、J に2本。橋は1本残す)使う: 得 {L0 - r['lap']:+.2f} 秒({r['used']} 本)→ 1本あたり {NV:.2f} 秒")

    # 過去車が届いた瞬間に焚いたときの、ニトロそのものの得(弾いて得るエネルギーは数えない)
    keep_prem = P["PREMIUM"]; P["PREMIUM"] = 0.0
    arr = []
    for k in range(4):
        plan = "".join("X" if i == k else "-" for i in range(4))
        r = simulate(plan, bars0=1.0, nitro_on=(), reserve=0.0)
        arr.append(L0 - r["lap"])
    P["PREMIUM"] = keep_prem
    print("  過去車が届いた瞬間に焚いた1本の得: " + " / ".join(f"{k + 1}台目({P['ARRIVE'][k]} 秒) {v:+.2f} 秒" for k, v in enumerate(arr)))
    print("  → 弾くために焚く1本は、場所と残りの直線の長さで価値が変わる。登り直線でも、ブレーキの直前(2台目が届く 11.0 秒)ではほぼ 0")

    print("\n=== 2. スリップストリームだけの価値(連結数を1周固定、ニトロなし) ===")
    rate = {0: 0.0}
    for n in (1, 2, 3, 4):
        r = simulate("----", n_fixed=n, use_nitro=False)
        rate[n] = (L0 - r["lap"]) / L0
        print(f"  連結 {n} 台(+{P['SLIP'][n] * 100:.0f}%)を1周: {r['lap']:.2f} 秒 → 得 {L0 - r['lap']:+.2f} 秒(1秒あたり {rate[n] * 1000:.1f} ミリ秒)")
    t_corner = sum(v for k, v in tsec.items() if O[IDS.index(k)]["kind"] != 'S')
    print(f"  参考: コーナーにいる時間 {t_corner:.1f} 秒(1周の {t_corner / L0 * 100:.0f}%)。ここは横グリップで速度が決まるので、スリップの得が出ない")

    print("\n=== 3. 5周の合計で比べる(開始時1本。ゲージは持ち越し。差がプラスなら単独より速い) ===")
    solo = race("----")
    drop_t = sum(tsec[s] for s in IDS[:IDS.index("G1")]) + 0.5       # 落下の入口
    cut_t = sum(tsec[s] for s in IDS[:IDS.index("D")]) + 0.5         # 切り通しの入口
    rows = [
        ("A 単独(過去車を全部見送る)", "----", {}),
        ("B 全部スマッシュ(見送って、次の直線で弾く=上限)", "SSSS", {}),
        ("B2 全部スマッシュ(届いた場所ですぐ弾く)", "XXXX", {}),
        ("C 全部連結して最後まで(ラインの代償 0%)", "CCCC", {}),
        ("C 全部連結して最後まで(代償 1%)", "CCCC", dict(line_loss=0.01)),
        ("C 全部連結して最後まで(代償 2%)", "CCCC", dict(line_loss=0.02)),
        ("C 全部連結して最後まで(代償 3%)", "CCCC", dict(line_loss=0.03)),
        ("C 全部連結して最後まで(代償 4%)", "CCCC", dict(line_loss=0.04)),
        ("D 連結。落下で切れて、橋で付き直す(代償 0%)", "CCCC", dict(break_at=drop_t, after_break="relink")),
        ("D 連結。落下で切れて、橋で付き直す(代償 2%)", "CCCC", dict(break_at=drop_t, after_break="relink", line_loss=0.02)),
        ("E 連結。落下で切れて、付き直さない(代償 0%)", "CCCC", dict(break_at=drop_t, after_break="lose")),
        ("F 前の2台を弾き、後ろの2台を連結(代償 0%)", "SSCC", {}),
        ("F 前の2台を弾き、後ろの2台を連結(代償 2%)", "SSCC", dict(line_loss=0.02)),
        ("G 前の2台を連結、後ろの2台は届いた尾根で弾く(代償 0%)", "CCXX", {}),
        ("G 前の2台を連結、後ろの2台は届いた尾根で弾く(代償 2%)", "CCXX", dict(line_loss=0.02)),
        ("H 全部連結。切り通しと落下だけ自分から離れる(代償 0%)", "CCCC", dict(release=("D", "G1", "G2", "G3", "G5"))),
        ("H 全部連結。切り通しと落下だけ自分から離れる(代償 4%)", "CCCC", dict(release=("D", "G1", "G2", "G3", "G5"), line_loss=0.04)),
        ("I 連結。落下で切れた過去車を、橋と最終直線で弾く(代償 0%)", "CCCC", dict(break_at=drop_t, after_break="cash")),
        ("I 連結。落下で切れた過去車を、橋と最終直線で弾く(代償 2%)", "CCCC", dict(break_at=drop_t, after_break="cash", line_loss=0.02)),
    ]
    res = {}
    for name, plan, kw in rows:
        r = race(plan, **kw)
        res[name.split()[0] + str(kw.get("line_loss", ""))] = solo["total"] - r["total"]
        print(f"  {name:<30} 5周 {r['total']:6.2f} 秒  差 {solo['total'] - r['total']:+5.2f} 秒  ニトロ {r['used']:2d} 本  スマッシュ {r['smashes']:2d} 回  OVERDRIVE {r['od']:5.1f} 秒  使えなかったエネルギー {r['wasted']:4.1f} 本")
    g_s = res["B"]

    print("\n=== 4. 過去のラインの質 × 列を保てる長さ(5周の差。秒) ===")
    print("  行: 連結中にコーナーが何 % 遅くなるか / 列: 列がどこまで保つか(切れたら橋で付き直す)")
    cols = [("最後まで", None), ("落下で切れ橋で付き直す", drop_t)]
    print("  代償     " + "  ".join(f"{c[0]:>10}" for c in cols) + f"   全部スマッシュ {g_s:+.2f} / 単独 +0.00")
    table4 = {}
    for ll in (0.0, 0.01, 0.02, 0.03, 0.04, 0.05, 0.06):
        cells = []
        for cname, bt in cols:
            kw = dict(line_loss=ll)
            if bt is not None:
                kw.update(break_at=bt, after_break="relink")
            g = solo["total"] - race("CCCC", **kw)["total"]
            table4[(ll, cname)] = g
            best = "連結" if g > max(g_s, 0) else ("スマッシュ" if g_s > 0 else "単独")
            cells.append(f"{g:+6.2f}({best})")
        e = solo["total"] - race("CCCC", line_loss=ll, break_at=drop_t, after_break="lose")["total"]
        best = "連結" if e > max(g_s, 0) else ("スマッシュ" if g_s > 0 else "単独")
        cells.append(f"{e:+6.2f}({best})")
        print(f"  {ll * 100:4.1f} %  " + "  ".join(f"{c:>16}" for c in cells))
    print("  (3列目は「落下で切れて、付き直さない」)")
    # 入れ替わる点(最後まで保つ場合)
    prev = None; cross = None
    for i in range(0, 81):
        ll = i / 1000
        g = solo["total"] - race("CCCC", line_loss=ll)["total"]
        if prev is not None and prev[1] >= g_s > g and cross is None:
            cross = prev[0] + (ll - prev[0]) * (prev[1] - g_s) / (prev[1] - g)
        prev = (ll, g)
    print(f"  最後まで保てる人で、連結とスマッシュが入れ替わる点: コーナー速度の代償 約 {cross * 100:.1f} %" if cross is not None else "  入れ替わる点なし")
    prev = None; cross0 = None
    for i in range(0, 121):
        ll = i / 1000
        g = solo["total"] - race("CCCC", line_loss=ll)["total"]
        if prev is not None and prev[1] >= 0 > g and cross0 is None:
            cross0 = prev[0] + (ll - prev[0]) * prev[1] / (prev[1] - g)
        prev = (ll, g)
    print(f"  連結が単独より遅くなる点: 代償 約 {cross0 * 100:.1f} %" if cross0 is not None else "  単独より遅くなる点なし")

    print("\n=== 5. 1台ごとの分かれ目(その台を弾くか、連結して歌わせるか) ===")
    print("式: 弾く  = PREMIUM × (1本の価値)")
    print("    連結 = T 秒の間の (スリップの増分 × T) + min(T, DRAIN)/DRAIN × (1本の価値)")
    smash_take = P["PREMIUM"] * NV
    print(f"    弾いた手取り = {P['PREMIUM']} × {NV:.2f} = {smash_take:.2f} 秒")
    for k in (1, 2, 3, 4):
        d_slip = rate[k] - rate[k - 1]
        tstar = None
        for i in range(1, 4000):
            Tt = i * 0.05
            if d_slip * Tt + min(Tt, P["DRAIN"]) / P["DRAIN"] * NV >= smash_take:
                tstar = Tt; break
        remain = L0 - P["ARRIVE"][k - 1]
        full = d_slip * remain + min(remain, P["DRAIN"]) / P["DRAIN"] * NV
        s = f"{tstar:4.1f} 秒より長く保てれば連結が得" if tstar and tstar <= remain else "この周では弾くほうが得"
        print(f"  {k} 台目(スリップの増分 毎秒 {d_slip * 1000:4.1f} ミリ秒): {s}。最後まで保つと {full:.2f} 秒(届くのは {P['ARRIVE'][k - 1]:.1f} 秒、残り {remain:.0f} 秒)")

    print("\n=== 6. 時代ごと(5周とも同じ時代で走ったと仮定) ===")
    for (eid, name, mla, mlo, vm) in T.ERAS:
        e = (mla, mlo, vm)
        s0 = race("----", era=e); a_ = race("SSSS", era=e)
        b0 = race("CCCC", era=e); b2 = race("CCCC", era=e, line_loss=0.02)
        print(f"  {name:<22} 単独 {s0['total']:6.2f} 秒 / スマッシュ {s0['total'] - a_['total']:+5.2f} / 連結(代償0%) {s0['total'] - b0['total']:+5.2f} / 連結(代償2%) {s0['total'] - b2['total']:+5.2f}")

    print("\n=== 7. 最終直線と 88 mph(1970-80年代、最終直線 %d m)===" % T.V["J"])
    for name, v0, slip, nit in (("きれいに出る(55 mph)・単独", 55, 0, False), ("壁に擦る(30 mph)・単独", 30, 0, False),
                                ("壁に擦る(30 mph)・ニトロ1本", 30, 0, True), ("壁に擦る(30 mph)・連結1台", 30, 0.02, False),
                                ("止まる(0 mph)・ニトロ1本", 0, 0, True), ("止まる(0 mph)・連結1台", 0, 0.02, False),
                                ("止まる(0 mph)・連結3台", 0, 0.08, False)):
        x, t = T.dist_to_88(v0 * MPH, 0.80, slip, nit)
        print(f"  {name:<28} 88 mph まで {x:4.0f} m → {'届く(直線の %d%% 地点)' % (x / T.V['J'] * 100) if x <= T.V['J'] else '未達(あと %d m 足りない)' % (x - T.V['J'])}")
    print(f"  未達の代償: +3.0 秒 + ゲージが空 + 出口が遅い。連結・ニトロの1周の得({g_s / 5:.2f}〜{res['C'] / 5:.2f} 秒)より大きい")

    print("\n=== 8. 干渉の点(LIVE)。順位には使わず、称号と解放に使う ===")
    PT = {1: 10, 2: 25, 3: 60, 4: 80}
    ar = P["ARRIVE"]
    full = sum(PT[k] * ((ar[k] if k < 4 else L0) - ar[k - 1]) for k in (1, 2, 3, 4))
    print(f"  全部連結を最後まで: 連結 {full:.0f} + ワープ 1000 + 3台以上でワープ 1000 = {full + 2000:.0f} 点/周")
    print(f"  全部スマッシュ: 300 × 4 = 1200、4連続なら ×1.5 で 1800 + ワープ 1000 = {1800 + 1000} 点/周")

    print("\n=== 9. 値を変えたとき(5周の差。秒)。入れ替わり点 = 連結(最後まで)とスマッシュが並ぶライン代償 ===")
    def cross_point():
        s = race("----")["total"]; b = s - race("SSSS")["total"]
        prev = None
        for i in range(0, 101, 2):
            ll = i / 1000
            g = s - race("CCCC", line_loss=ll)["total"]
            if prev is not None and prev[1] >= b > g:
                return b, prev[0] + (ll - prev[0]) * (prev[1] - b) / (prev[1] - g)
            prev = (ll, g)
        return b, None
    keep_d, keep_p, keep_s = P["DRAIN"], P["PREMIUM"], dict(P["SLIP"])
    for drain in (20.0, 30.0, 40.0):
        for prem in (1.0, 1.25, 1.5):
            P["DRAIN"], P["PREMIUM"] = drain, prem
            s = race("----")["total"]; c0 = s - race("CCCC")["total"]
            e = s - race("CCCC", break_at=drop_t, after_break="lose")["total"]
            b, cp = cross_point()
            print(f"  渡す秒数 {drain:4.0f} / 弾く倍率 {prem:4.2f}: スマッシュ {b:+5.2f} / 連結(最後まで) {c0:+5.2f} / 連結(落下で切れて付き直さない) {e:+5.2f} / 入れ替わり点 " + (f"{cp * 100:.1f} %" if cp is not None else "なし"))
    P["DRAIN"], P["PREMIUM"] = keep_d, keep_p
    for mul in (0.5, 1.0, 1.5):
        P["SLIP"] = {k: v * mul for k, v in keep_s.items()}
        s = race("----")["total"]; c0 = s - race("CCCC")["total"]
        b, cp = cross_point()
        print(f"  スリップを {mul:.1f} 倍: スマッシュ {b:+5.2f} / 連結(最後まで) {c0:+5.2f} / 入れ替わり点 " + (f"{cp * 100:.1f} %" if cp is not None else "なし"))
    P["SLIP"] = keep_s
