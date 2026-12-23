# -*- coding: utf-8 -*-
"""PARADOX RALLY 88: 収支の検算。
連結(トレイン)・スマッシュ・見送りで「何秒の得か」を、track.py の骨格の上で数える。
実行: python balance.py
数値はすべて仮。規則は docs/features/ の past-cars、train、smash-nitro の各 design.md に対応する。

この計算が守る規則
- 過去車は1周に4台。1台ごとにニトロ1本ぶんのエネルギーを持つ
- 過去車は自車の前を走り、自車が 1 m 進むごとに KAPPA m ずつ近づく(接近速度 = 自車の速度 × KAPPA。上限 APPROACH_MAX)。
  k 台目は、自車が地点 REACH[k] に来たときに、列の先頭(列が無ければ自車)の車間1つ前(LINK_T 秒)に届く
- 連結: 届いた過去車の後ろ(列があれば列)に LINK_T 秒とどまると連結する。ニトロが効いている間は連結しない
- 連結中の過去車は、1台あたり DRAIN 秒かけてエネルギーをゲージへ渡す。連結数に応じて最高速と加速が上がる
- 見送り: 連結しなかった過去車は自車を通り過ぎ、REAPPEAR_T 秒後に前方 REAPPEAR_D m へ現れ直す(1周に各車 REAPPEAR_MAX 回まで)
- スマッシュ: 未連結の過去車が射程 RANGE m 以内(列があれば列の先頭から)にいるときにニトロを焚くと、
  いちばん近い1台が狙いになり、TARGET_V m/s で近づいて当たる。残りのエネルギー × PREMIUM(今は 1.0)がゲージへ戻り、その過去車はこの周は消える。
  1本で弾けるのは1台。狙いは焚いた瞬間に決まり、あとから射程に入った過去車は狙いにならない
- 列が切れる: 列の主のラインから外れたまま GRACE 秒。切れた過去車は未連結に戻り、その位置からまた近づく。RELINK 秒は連結し直せない
- ミスありの過去車は、記録でミスした地点に来ると消える(残りのエネルギーは失われる)
- ゲージは3本まで。あふれた分は捨てる。レース開始時に1本。ゲートで過去車は入れ替わる

この計算が扱わないもの(試遊で測る)
- 左右の動き。「ラインに合わせている / 外れている」は区間ごとに与える。障害物、クラッシュ、狙いを外すことは起きない
- 列の主のラインに合わせる代償。line_loss(連結中のコーナーの限界速度を何割落とすか)を仮に置いた感度としてだけ見る
"""
import track as T

MPH = T.MPH
X, Y, O, PTS, TOTAL = T.build()
IDS = [c["id"] for c in O]
S0 = {c["id"]: sum(k["L"] for k in O[:i]) for i, c in enumerate(O)}
LEN = {c["id"]: c["L"] for c in O}
ERA80 = (0.80, 0.80, 1.0)

P = dict(
    SLIP={0: 0.00, 1: 0.02, 2: 0.04, 3: 0.08, 4: 0.10},   # 連結数ごとの最高速と加速の上乗せ
    DRAIN=30.0,                                           # 1台のエネルギーを渡し終えるまでの秒
    PREMIUM=1.00,                                         # スマッシュで戻る量の倍率(1.0 = 残りのエネルギーがそのまま戻る)
    GAUGE_MAX=3.0, SEED=1.0,
    LINK_T=0.44,                                          # 車間(秒)。連結までにとどまる秒も同じ
    GAP_MIN=7.0,                                          # 車間の下限 m
    KAPPA=0.10,                                           # 過去車が近づく速さ = 自車の速度 × KAPPA
    APPROACH_MAX=4.9,                                     # 近づく速さの上限 m/s
    REACH=[300.0, 370.0, 530.0, 650.0],                   # 過去車が届く地点(ゲートからの m)。登り直線に2台、尾根に2台
    RANGE=25.0,                                           # スマッシュの射程 m
    TARGET_V=15.0,                                        # 狙いになった過去車が近づく速さ m/s
    GRACE=1.0,                                            # ラインから外れて列が切れるまでの秒
    RELINK=2.0,                                           # 列が切れてから連結し直せるまでの秒
    REAPPEAR_T=6.0, REAPPEAR_D=30.0, REAPPEAR_MAX=2,      # 現れ直し: 秒、前方 m、1周に各車の回数
    NO_REAPPEAR=150.0,                                    # ゲートの手前この距離からは現れ直さない
    SMASH_DV=2.0,                                         # ニトロなしの接触(プッシュ)で失う速度 m/s
    MISS_PENALTY=3.0, MISS_EXIT=50.0,                     # 88 未達: 加算の秒、次の周の出口速度 mph
)
# ニトロの使い方(方針)。on = ふつうのニトロを使う直線 / quota = 1周にその直線で使う本数 / keep = 使ったあとに残す本数
# smash_on = 作戦 'S' の過去車を弾いてよい直線 / last = 最終周だけ差し替える項目
POLICIES = {
    "登り・橋・最終": dict(on=("C", "H", "J"), quota={"C": 1, "H": 1, "J": 2}, keep={"H": 1}, smash_on=("C", "G4", "H", "J"),
                    last=dict(quota={"C": 1, "H": 1, "J": 3}, keep={})),
    "橋・最終": dict(on=("H", "J"), quota={"H": 1, "J": 2}, keep={"H": 1}, smash_on=("C", "G4", "H", "J"),
                 last=dict(quota={"H": 2, "J": 3}, keep={})),
    "最終だけ": dict(on=("J",), quota={"J": 2}, keep={}, smash_on=("C", "G4", "H", "J"), last=dict(quota={"J": 3})),
    "全部の直線": dict(on=("C", "G4", "H", "J"), quota={"C": 1, "G4": 1, "H": 1, "J": 2}, keep={}, smash_on=("C", "G4", "H", "J"),
                  last=dict(quota={"C": 1, "G4": 1, "H": 2, "J": 3})),
    "登りと最終で弾く": dict(on=("H", "J"), quota={"H": 1, "J": 2}, keep={"H": 1}, smash_on=("C", "J"),
                     last=dict(quota={"H": 2, "J": 3}, keep={})),
    "橋と最終で弾く": dict(on=("H", "J"), quota={"H": 1, "J": 2}, keep={"H": 1}, smash_on=("H", "J"),
                    last=dict(quota={"H": 2, "J": 3}, keep={})),
}
DEFAULT_POLICY = "登り・橋・最終"

def gap(v):
    """車間 m(LINK_T 秒ぶん。下限 GAP_MIN)。"""
    return max(P["GAP_MIN"], P["LINK_T"] * v)

def smash_time_loss(v=30.0, dv=None):
    """ニトロなしで当てたとき(プッシュ)。速度 v で dv 失い、加速で取り戻すまでの遅れ = dv * t_rec / 2 / v。"""
    dv = P["SMASH_DV"] if dv is None else dv
    a = T.CAR["a0"] * (1 - (v / T.CAR["vtop"]) ** 2)
    t_rec = dv / a
    return (dv * t_rec / 2) / v, a, t_rec

def simulate(plan="CCCC", bars0=0.0, era=ERA80, line_loss=0.0, release=(), after="relink", miss=None, n_fixed=None,
             policy=DEFAULT_POLICY, use_nitro=True, free=None, last_lap=False, v_start=None, log=None):
    """1周を走る。
    plan: 4台それぞれの扱い。'C'=連結する / 'S'=弾く(smash_on の直線で射程に入ったら焚く。それまでは見送る)
          / 'X'=弾く(射程に入ったらどこでもすぐ焚く)/ '-'=見送る / '.'=その過去車はいない(1台だけを比べるとき用)。
          列を保っている間に届いた過去車は、扱いに関係なく列に加わる(規則どおり)。
          射程に未連結の過去車がいる間は、ふつうのニトロを焚かない(焚けば、規則どおりその過去車を弾いてしまうため)
    line_loss: 連結中、コーナーの限界速度を何割落とすか(仮に置く感度。ブレーキの逆算にも入れる)
    release: この区間ではラインに合わせない(合わせられない)。GRACE 秒で列が切れる
    after: 列が切れたあと。'relink'=区間を出たらまた合わせる / 'cash'=切れた過去車を弾く('S' 扱い)/ 'lose'=この周はもう合わせない
    miss: 4台それぞれのミス地点(ゲートからの m)。None はクリーン
    n_fixed: 連結数を1周固定する(スリップだけを測る式の確認用。過去車は出さない)
    free: 直線の id を渡すと、方針を無視して、その直線であるだけ焚く(1本の価値を測るとき用)
    log: リストを渡すと、出来事(秒、位置、区間、内容)を入れる
    """
    pol = dict(POLICIES[policy])
    if last_lap:
        pol.update(pol.get("last", {}))
    n_g = len(P["REACH"])
    # rem = 列の先頭(列が無ければ自車)の車間1つ前から、さらに何 m 先にいるか。due = そこへ届く予定の地点
    gh = [dict(k=i, state='far', rem=P["KAPPA"] * P["REACH"][i], due=P["REACH"][i], energy=1.0, re=0, dwell=0.0, back_t=0.0, hit_t=0.0,
               plan=(plan[i] if i < len(plan) else '-'), miss=(miss[i] if miss else None)) for i in range(n_g)]
    for g in gh:
        if n_fixed is not None or g["plan"] == '.':
            g["state"] = 'gone'; g["energy"] = 0.0
    has_smash = any(c in ('S', 'X') for c in plan) or after == "cash"
    train = []                                    # 連結中の過去車。先頭の要素が列の主(自車のすぐ前)
    st = dict(bars=bars0, nit=0.0, used=0, smashes=0, wasted=0.0, linked_t=0.0, od_t=0.0, off_t=0.0, lock=-1.0, gave_up=False,
              fired={}, dist=[0.0] * 5, breaks=0, failed_dt=0.0, links=0, passes=0, lost=0.0, cur_n=0)

    def shift(s, d, skip=None):
        """列の長さが変わったとき。もう届く予定の地点を過ぎた過去車は、その場所に居続けるので、基準(列の先頭)からの距離が d だけ変わる。
        まだ予定の地点より手前の過去車は、新しい先頭へ届くように向かい直す(届く地点は変わらない)。"""
        for g in gh:
            if g["state"] == 'far' and g is not skip:
                g["rem"] = g["rem"] + d if s >= g["due"] else P["KAPPA"] * (g["due"] - s)

    def ev(t, p, text):
        if log is not None:
            log.append((t, p["s"], p["id"], text))

    def add(x):
        room = P["GAUGE_MAX"] - st["bars"]
        st["wasted"] += max(0.0, x - room)
        st["bars"] += min(x, room)

    def boost(p, t, v):
        ds = p["ds"]; dt = ds / max(v, 1.0)
        s, sid = p["s"], p["id"]
        G_ = gap(v)
        s_in = s - S0[sid]; remain = LEN[sid] - s_in
        aligned = (sid not in release) and not st["gave_up"]
        # 1. ミス地点に来た過去車は消える
        for g in gh:
            if g["miss"] is None or g["state"] in ('gone', 'behind'):
                continue
            ahead = (train.index(g) + 1) * G_ if g["state"] == 'link' else (len(train) + 1) * G_ + g["rem"]
            if s + ahead >= g["miss"]:
                if g["state"] == 'link':
                    train.remove(g)
                    shift(s, +G_)                       # 列が1台ぶん縮む
                st["lost"] += g["energy"]
                ev(t, p, f"{g['k'] + 1}台目がミス地点で消える(残り {g['energy']:.2f} 本を失う)")
                g["state"] = 'gone'; g["energy"] = 0.0
        # 2. 狙いに当たる
        for g in gh:
            if g["state"] == 'tgt' and t >= g["hit_t"]:
                got = g["energy"] * P["PREMIUM"]
                add(got); st["smashes"] += 1
                ev(t, p, f"{g['k'] + 1}台目をスマッシュ(+{got:.2f} 本 → {st['bars']:.2f} 本)")
                g["state"] = 'gone'; g["energy"] = 0.0
        # 3. 列が切れる(ラインから外れたまま GRACE 秒)
        if train and not aligned:
            st["off_t"] += dt
            if st["off_t"] >= P["GRACE"]:
                shift(s, +len(train) * G_)              # 列の先頭が無くなり、基準が自車に戻る
                for idx, g in enumerate(train):
                    g["state"] = 'far'; g["rem"] = idx * G_; g["due"] = s; g["dwell"] = 0.0
                    if after == "cash":
                        g["plan"] = 'S'
                ev(t, p, f"列が切れる({len(train)} 台)")
                train.clear(); st["breaks"] += 1; st["lock"] = t + P["RELINK"]; st["off_t"] = 0.0
                if after == "lose":
                    st["gave_up"] = True
        else:
            st["off_t"] = 0.0
        # 4. 未連結の過去車が近づく。届いたら、とどまって連結する。合わせなければ通り過ぎる
        far = sorted((g for g in gh if g["state"] == 'far'), key=lambda g: g["rem"])
        waiting = 0
        linked_now = False
        for g in far:
            g["rem"] -= min(P["KAPPA"] * ds, P["APPROACH_MAX"] * dt)
            slot = waiting * G_                         # 先に届いて待っている過去車がいれば、その後ろに並ぶ
            if g["rem"] <= slot:
                if aligned and (train or g["plan"] == 'C'):
                    g["rem"] = slot
                    waiting += 1
                    if waiting == 1 and st["nit"] <= 0 and t >= st["lock"] and not linked_now:
                        g["dwell"] += dt
                        if g["dwell"] >= P["LINK_T"]:   # 連結は1回の計算で1台まで
                            g["state"] = 'link'; train.append(g); st["links"] += 1; linked_now = True
                            ev(t, p, f"{g['k'] + 1}台目が連結({len(train)} 台)")
                else:
                    g["dwell"] = 0.0
                    if g["rem"] <= -(len(train) + 1) * G_:
                        g["state"] = 'behind'; g["back_t"] = t + P["REAPPEAR_T"]; st["passes"] += 1
                        ev(t, p, f"{g['k'] + 1}台目を見送る")
        if linked_now:
            shift(s, -G_, skip=train[-1])               # 列の先頭が1台ぶん前へ出る
        # 5. 見送った過去車が前方へ現れ直す
        for g in gh:
            if g["state"] == 'behind' and t >= g["back_t"]:
                if g["re"] < P["REAPPEAR_MAX"] and s < TOTAL - P["NO_REAPPEAR"]:
                    g["state"] = 'far'; g["re"] += 1; g["dwell"] = 0.0; g["due"] = s
                    g["rem"] = P["REAPPEAR_D"] - G_           # 列の先頭(列が無ければ自車)の REAPPEAR_D m 前方
                    ev(t, p, f"{g['k'] + 1}台目が現れ直す({g['re']} 回目)")
                else:
                    g["state"] = 'gone'
        # 6. エネルギーの受け渡し
        n = len(train)
        for g in train:
            d = min(g["energy"], dt / P["DRAIN"])
            g["energy"] -= d; add(d)
        if n_fixed is not None:
            n = n_fixed
        st["linked_t"] += dt if n > 0 else 0.0
        st["od_t"] += dt if n >= 3 else 0.0
        st["dist"][min(n, 4)] += ds
        st["cur_n"] = n
        # 7. ニトロ
        st["nit"] = max(0.0, st["nit"] - dt)
        if use_nitro and st["nit"] <= 0 and st["bars"] >= 1 - 1e-9:
            near = [g for g in gh if g["state"] == 'far' and G_ + g["rem"] <= P["RANGE"]]
            straight = p["R"] == 0 and s_in >= 3 and remain >= 40
            fire = None
            if free is not None:
                if sid == free and straight:
                    fire = "plain"
            elif near:
                g = min(near, key=lambda g: g["rem"])
                if g["plan"] == 'X' or (g["plan"] == 'S' and sid in pol["smash_on"] and straight):
                    fire = g
                # 射程に過去車がいる間は、ふつうのニトロを焚かない(焚けば、その過去車を弾いてしまう)
            else:
                pending = any(g["plan"] in ('S', 'X') and g["state"] in ('far', 'behind') for g in gh)
                # 弾く作戦では、次に弾くための1本を残す(最終周は、弾く相手が残っている間だけ)
                reserve = 1.0 if (pending or (has_smash and not last_lap)) else 0.0
                if sid in pol["on"] and straight and st["fired"].get(sid, 0) < pol["quota"].get(sid, 1) \
                        and st["bars"] - 1 >= reserve + pol["keep"].get(sid, 0) - 1e-9:
                    fire = "plain"
                elif st["bars"] >= P["GAUGE_MAX"] - 0.05 and p["R"] == 0 and s_in >= 3 and remain >= 20:
                    fire = "plain"                      # あふれそうなら、どの直線でも1本使う(捨てるよりまし)
            if fire is not None:
                st["bars"] -= 1; st["nit"] = T.NITRO_T; st["used"] += 1
                if fire == "plain":
                    st["fired"][sid] = st["fired"].get(sid, 0) + 1
                    ev(t, p, f"ニトロ(残り {st['bars']:.2f} 本)")
                else:
                    d_head = max(0.0, G_ + fire["rem"])
                    fire["state"] = 'tgt'; fire["hit_t"] = t + d_head / P["TARGET_V"]
                    ev(t, p, f"ニトロで {fire['k'] + 1}台目を狙う({d_head:.0f} m 先。残り {st['bars']:.2f} 本)")
        elif use_nitro and st["nit"] <= 0 and free is None:
            if st["bars"] < 1 - 1e-9 and any(g["state"] == 'far' and g["plan"] in ('S', 'X') and G_ + g["rem"] <= P["RANGE"] for g in gh):
                st["failed_dt"] += dt                   # 弾きたい過去車が射程にいるのに、ゲージが1本に足りない時間
        sl = P["SLIP"][min(n, 4)]
        vm = am = 1 + sl
        if st["nit"] > 0:
            vm *= T.NITRO_V; am *= T.NITRO_A
        return vm, am

    def corner_mul(p, t):
        return 1.0 - line_loss if (st["cur_n"] > 0 and line_loss > 0) else 1.0

    info = {}
    prof, lap, vend = T.lap_profile(PTS, era[0], era[1], era[2], boost=boost, corner_mul=corner_mul,
                                    v_start=(T.V88 if v_start is None else v_start), info=info)
    ok = vend >= T.V88
    left = sum(g["energy"] for g in gh)
    return dict(lap=lap, gate=vend / MPH, ok=ok, used=st["used"], bars=st["bars"], linked=st["linked_t"], od=st["od_t"],
                n_gate=st["cur_n"], smashes=st["smashes"], wasted=st["wasted"], left=left, lost=st["lost"], dist=st["dist"],
                breaks=st["breaks"], failed=st["failed_dt"], links=st["links"], passes=st["passes"], over=info.get("over", 0))

def race(plan="CCCC", laps=5, **kw):
    """5周。ゲージは周をまたいで持ち越す。開始時に SEED 本。88 に届かなかった周は、加算と、ゲージ 0、遅い出口。"""
    bars, tot, v0 = P["SEED"], 0.0, None
    acc = dict(used=0, od=0.0, linked=0.0, wasted=0.0, smashes=0, breaks=0, failed=0.0, miss88=0, over=0, links=0, lost=0.0, dist=[0.0] * 5)
    for i in range(laps):
        r = simulate(plan, bars0=bars, last_lap=(i == laps - 1), v_start=v0, **kw)
        tot += r["lap"]; bars = r["bars"]; v0 = None
        if not r["ok"]:
            tot += P["MISS_PENALTY"]; bars = 0.0; v0 = P["MISS_EXIT"] * MPH; acc["miss88"] += 1
        for k in ("used", "od", "linked", "smashes", "breaks", "failed", "over", "links", "lost"):
            acc[k] += r[k]
        acc["wasted"] += r["wasted"] + r["left"]
        acc["dist"] = [a + b for a, b in zip(acc["dist"], r["dist"])]
    acc.update(total=tot, bars=bars)
    return acc

def best_race(plan="CCCC", policies=None, **kw):
    """ニトロの使い方を POLICIES の中から選び、5周が最も速いものを返す(探した範囲での最良。上限ではない)。"""
    best = None
    for name in (policies or POLICIES):
        r = race(plan, policy=name, **kw)
        if best is None or r["total"] < best["total"]:
            best = r; best["policy"] = name
    return best

def section_times(era=ERA80):
    prof, lap, _ = T.steady_lap(PTS, era[0], era[1], era[2])
    tsec = {}
    for q, q2 in zip(prof, prof[1:] + [dict(t=lap)]):
        tsec[q["id"]] = tsec.get(q["id"], 0.0) + (q2["t"] - q["t"])
    return tsec, lap

DROP = ("G1", "G2", "G3", "G4", "G5")           # 落下の区間
ON_CLIMB = [n for n in POLICIES if "C" in POLICIES[n]["smash_on"]]   # 登り直線で弾く方針だけ(作戦の名前と中身を合わせるため)
LIVE_PT = {1: 40, 2: 100, 3: 240, 4: 320}       # 干渉の点: 連結したまま 100 m 進むごとの点
NONE = "...."                                   # 過去車がいない(比べる相手。「単独」)
SEARCH = [a + b + c + d for a in "CS" for b in "CS" for c in "CSX" for d in "CSX"]   # 作戦の総当たり(36通り)

def live_points(dist):
    return sum(LIVE_PT[k] * dist[k] / 100.0 for k in (1, 2, 3, 4))

def best_plan(plans=None, **kw):
    """作戦を総当たりして、5周が最も速いものを返す。"""
    best = None
    for pl in (plans or SEARCH):
        r = best_race(pl, **kw)
        if best is None or r["total"] < best["total"]:
            best = r; best["plan"] = pl
    return best

def show(lg):
    for (t, s, sid, tx) in lg:
        print(f"    {t:5.1f} 秒 {s:5.0f} m {sid:<3} {tx}")

if __name__ == "__main__":
    base = simulate(NONE, use_nitro=False)
    L0 = base["lap"]
    tsec, _ = section_times()
    print("=== 0. 前提 ===")
    print(f"骨格 {TOTAL:.0f} m / 1970-80年代 / 単独・ニトロなしの1周 {L0:.2f} 秒 / ゲート {base['gate']:.1f} mph")
    loss, a, trec = smash_time_loss()
    print(f"ニトロなしの接触(プッシュ)で失う分: 30 m/s で {P['SMASH_DV']} m/s 失う → 加速 {a:.2f} m/s2 で {trec:.2f} 秒で戻る → {P['SMASH_DV']}×{trec:.2f}/2/30 = {loss:.3f} 秒")
    print(f"過去車が近づく速さ: 自車の速度 × {P['KAPPA']}(上限 {P['APPROACH_MAX']} m/s)。88 mph で {T.V88 * P['KAPPA']:.2f} m/s、素の最高速 {T.CAR['vtop'] / MPH:.0f} mph で {T.CAR['vtop'] * P['KAPPA']:.2f} m/s。"
          f"上限に当たるのは、自車が {P['APPROACH_MAX'] / P['KAPPA'] / MPH:.1f} mph を超えるとき"
          f"(4台連結の最高速 {T.CAR['vtop'] * 1.10 / MPH:.1f} mph と、ニトロ中の最大 {T.CAR['vtop'] * T.NITRO_V / MPH:.1f} mph)")
    print("ゲートを出た瞬間に過去車が見える位置(88 mph、車間 %.1f m): " % gap(T.V88) +
          " / ".join(f"{k + 1}台目 {gap(T.V88) + P['KAPPA'] * r:.0f} m 前方" for k, r in enumerate(P["REACH"])))
    print("届く地点(ゲートからの m): " + " / ".join(f"{k + 1}台目 {r:.0f}(区間 {next(i for i in reversed(IDS) if S0[i] <= r)})" for k, r in enumerate(P["REACH"])))
    print("スマッシュの射程に入るのは、届く地点の何 m 手前か: " +
          " / ".join(f"{name} {(P['RANGE'] - gap(v * MPH)) / P['KAPPA']:.0f} m" for name, v in (("48 mph(第1コーナー)", 48), ("60 mph", 60), ("88 mph", 88))))

    print("\n=== 0b. 過去車が届く時刻(規則どおりに動かした結果。ニトロなし)===")
    for name, plan in (("全部連結する", "CCCC"), ("全部見送る", "----")):
        print(f"  [{name}]")
        for (eid, ename, mla, mlo, vm) in T.ERAS:
            if eid not in ("ancient", "y1980", "farfut"):
                continue
            lg = []
            r = simulate(plan, era=(mla, mlo, vm), use_nitro=False, log=lg)
            key = "連結" if plan == "CCCC" else "見送る"
            hits = [(t, s, sid, tx) for (t, s, sid, tx) in lg if key in tx and "現れ直す" not in tx]
            print(f"    {ename:<22} " + " / ".join(f"{tx.split('台目')[0]}台目 {s:4.0f} m({sid}){t:5.1f} 秒" for (t, s, sid, tx) in hits[:4]) +
                  (f" / OVERDRIVE {r['od']:.1f} 秒" if plan == "CCCC" else f" / 見送り {r['passes']} 回"))
    print("  1970-80年代で全部見送ったときの出来事(現れ直しを含む)")
    lg = []
    simulate("----", use_nitro=False, log=lg)
    show(lg)

    print("\n=== 1. ニトロ1本の価値(使う直線ごと。過去車はいないと仮定) ===")
    print(f"概算の式: 39.3 m/s × 20% × {T.NITRO_T} 秒 = 14.0 m → 14.0 / 39.3 = 0.36 秒")
    nv = {}
    for sid in ("A", "C", "G4", "H", "J"):
        r = simulate(NONE, bars0=1.0, free=sid)
        nv[sid] = L0 - r["lap"]
        print(f"  {sid:<3} で1本: 1周 {r['lap']:.2f} 秒 → 得 {nv[sid]:+.2f} 秒(ゲート {r['gate']:.1f} mph)")
    for sid in ("C", "H", "J"):
        r = simulate(NONE, bars0=2.0, free=sid)
        print(f"  {sid} で2本続けて: 得 {L0 - r['lap']:+.2f} 秒(2本目は {L0 - r['lap'] - nv[sid]:+.2f} 秒)")
    r = simulate(NONE, bars0=3.0, policy="登り・橋・最終")
    print(f"  3本を「登り 1・最終 2」で使う: 得 {L0 - r['lap']:+.2f} 秒({r['used']} 本)→ 1本あたり {(L0 - r['lap']) / r['used']:.2f} 秒")

    print("\n=== 2. スリップストリームだけの価値(連結数を1周固定、ニトロなし) ===")
    rate = {0: 0.0}
    for n in (1, 2, 3, 4):
        r = simulate(NONE, n_fixed=n, use_nitro=False)
        rate[n] = (L0 - r["lap"]) / L0
        print(f"  連結 {n} 台(+{P['SLIP'][n] * 100:.0f}%)を1周: {r['lap']:.2f} 秒 → 得 {L0 - r['lap']:+.2f} 秒(1秒あたり {rate[n] * 1000:.1f} ミリ秒)")
    t_corner = sum(v for k, v in tsec.items() if O[IDS.index(k)]["kind"] != 'S')
    print(f"  参考: コーナーにいる時間 {t_corner:.1f} 秒(1周の {t_corner / L0 * 100:.0f}%)。ここは横グリップで速度が決まるので、スリップの得が出ない")

    print("\n=== 3. 5周の合計で比べる(開始時1本。ゲージは持ち越し。差がプラスなら単独より速い) ===")
    print("  単独 = 過去車に関わらず、開始時の1本だけを使う走り。代償は 0% と置く")
    print("  ニトロの使い方は、用意した方針の中でいちばん速かったものを載せる(探した範囲での最良。上限ではない)")
    solo = best_race(NONE)
    rows = [
        ("A 単独(過去車に関わらない)", NONE, {}),
        ("B 全部弾く(直線で射程に入ったら焚く)", "SSSS", {}),
        ("B2 全部弾く(射程に入ったらどこでもすぐ焚く)", "XXXX", {}),
        ("C 全部連結して、最後まで保つ", "CCCC", {}),
        ("D 全部連結。落下では保てず、橋からまた合わせる", "CCCC", dict(release=DROP, after="relink")),
        ("I 全部連結。落下で切れた過去車を、橋と最終直線で弾く", "CCCC", dict(release=DROP, after="cash")),
        ("H 全部連結。切り通しと落下では保てない", "CCCC", dict(release=("D",) + DROP, after="relink")),
        ("F 1台目と2台目を登り直線で弾き、3台目と4台目を連結", "SSCC", dict(policies=ON_CLIMB)),
        ("F2 1台目だけ登り直線で弾き、残りを連結", "SCCC", dict(policies=ON_CLIMB)),
        ("G 1台目と2台目を連結、3台目と4台目は届く前に弾く", "CCXX", {}),
    ]
    res = {}
    def line(name, r):
        return (f"  {name:<28} 5周 {r['total']:6.2f} 秒  差 {solo['total'] - r['total']:+5.2f}  ニトロ {r['used']:2d} 本  スマッシュ {r['smashes']:2d}  連結 {r['links']:2d} 回"
                f"  切れ {r['breaks']:d} 回  連結の時間 {r['linked']:5.1f} 秒  OVERDRIVE {r['od']:5.1f} 秒  使えなかったエネルギー {r['wasted']:4.1f} 本  方針「{r['policy']}」"
                + (f"  [弾けずに待った {r['failed']:.1f} 秒]" if r["failed"] > 0.05 else "")
                + (f"  [コーナー超過 {r['over']}]" if r["over"] else "") + (f"  [未達 {r['miss88']}]" if r["miss88"] else ""))
    for name, plan, kw in rows:
        r = best_race(plan, **kw)
        res[name.split()[0]] = solo["total"] - r["total"]
        print(line(name, r))
    bp = best_plan()
    print(line(f"総当たりの最良(作戦 {bp['plan']})", bp))
    bpd = best_plan(release=DROP, after="relink")
    print(line(f"落下で切れる人の最良(作戦 {bpd['plan']})", bpd))
    g_s = res["B"]
    print("  作戦の文字は、1台目から4台目の扱い(C = 連結 / S = 直線で弾く / X = 射程に入ったらすぐ弾く)。")
    print("  列を保っている間に届いた過去車は列に加わるので、実際に起きた回数は「スマッシュ」「連結」の欄で読む")
    print("  方針による幅(同じ作戦で、ニトロの使い方だけを変えたとき):")
    for nm, pl in (("全部弾く", "SSSS"), ("全部連結", "CCCC"), ("1台目だけ弾く", "SCCC")):
        vals = [solo["total"] - race(pl, policy=k)["total"] for k in (ON_CLIMB if pl == "SCCC" else POLICIES)]
        print(f"    {nm}: {min(vals):+.2f} 〜 {max(vals):+.2f}")
    print("  → ニトロをいつ使うかで 1 秒前後動く。0.5 秒より小さい差は、優劣として読まない")
    print("  1周の出来事の例(作戦 C、1周目、ゲージ 1 本から)")
    lg = []; simulate("CCCC", bars0=1.0, log=lg); show(lg)
    print("  1周の出来事の例(作戦 B、ゲージ 1 本から。方針「最終だけ」)")
    lg = []; simulate("SSSS", bars0=1.0, policy="最終だけ", log=lg); show(lg)
    print("  1周の出来事の例(作戦 F2、ゲージ 1 本から)")
    lg = []; simulate("SCCC", bars0=1.0, log=lg); show(lg)
    print("  1周の出来事の例(作戦 D、ゲージ 1 本から)")
    lg = []; simulate("CCCC", bars0=1.0, release=DROP, after="relink", log=lg); show(lg)

    print("\n=== 4. ラインの代償を仮に置いたとき(5周の差。秒)。代償は試遊で測るまで分からない ===")
    print("  代償 = 連結している間、コーナーの限界速度が何 % 落ちるか。ブレーキの逆算にも入れてある")
    print(f"  全部弾く {g_s:+.2f} / 単独 +0.00。括弧は、総当たりで最良だった作戦と、5周で実際に起きたスマッシュ(弾)と連結(連)の回数")
    print("  代償     全部連結(最後まで)  総当たりの最良          全部連結(落下で切れ橋から)  総当たりの最良")
    for ll in (0.0, 0.01, 0.02, 0.03, 0.04, 0.06):
        c = solo["total"] - best_race("CCCC", line_loss=ll)["total"]
        b1 = best_plan(line_loss=ll)
        d = solo["total"] - best_race("CCCC", line_loss=ll, release=DROP, after="relink")["total"]
        b2 = best_plan(line_loss=ll, release=DROP, after="relink")
        print(f"  {ll * 100:4.1f} %   {c:+6.2f}             {solo['total'] - b1['total']:+6.2f}({b1['plan']}。弾 {b1['smashes']}・連 {b1['links']})      "
              f"{d:+6.2f}                  {solo['total'] - b2['total']:+6.2f}({b2['plan']}。弾 {b2['smashes']}・連 {b2['links']})")

    def cross(target, **kw):
        prev = None
        for i in range(0, 81, 5):
            ll = i / 1000
            g = solo["total"] - best_race("CCCC", line_loss=ll, **kw)["total"]
            if prev is not None and prev[1] >= target > g:
                return prev[0] + (ll - prev[0]) * (prev[1] - target) / (prev[1] - g)
            if prev is None and g < target:
                return -1.0
            prev = (ll, g)
        return None
    def say(c):
        return "この範囲には無い" if c is None else ("代償 0% でも下回る" if c < 0 else f"約 {c * 100:.1f} %")
    print("  全部連結(最後まで)が、全部弾くと並ぶ代償: " + say(cross(g_s)))
    print("  全部連結(落下で切れ橋から)が、全部弾くと並ぶ代償: " + say(cross(g_s, release=DROP, after="relink")))
    print("  全部連結(最後まで)が、単独より遅くなる代償: " + say(cross(0.0)))
    r0 = best_race("CCCC"); r1 = best_race("CCCC", line_loss=0.01)
    print(f"  代償 1% あたりの損(全部連結、最後まで): 5周で {r1['total'] - r0['total']:.2f} 秒")

    print("\n=== 5. 1台だけを見たときの分かれ目(ほかの3台はいないと仮定。5周の差。秒)===")
    print("  連結は、その1台をミス地点まで保つ(ミス地点で消える)。弾くは、その1台を直線で弾く。")
    print("  ○ = 連結のほうが速い / × = 弾くほうが速い / △ = 差が 0.25 秒未満(優劣として読まない)")
    spots = [("クリーン", None), ("すり鉢の入口", S0["I1"] + 5), ("橋の入口", S0["H"] + 5),
             ("落下の入口", S0["G1"] + 5), ("頂上", S0["F"] + 5), ("尾根の中ほど", S0["E4"] + 5), ("切り通し", S0["D"] + 5)]
    print("  台     弾く    連結して保つ(ミス地点): " + "  ".join(f"{n}" for n, _ in spots))
    for k in range(4):
        pl_s = "".join("S" if i == k else "." for i in range(4))
        pl_c = "".join("C" if i == k else "." for i in range(4))
        gs = solo["total"] - best_race(pl_s)["total"]
        cells = []
        for n, m in spots:
            ms = [m if i == k else None for i in range(4)]
            gc = solo["total"] - best_race(pl_c, miss=ms)["total"]
            cells.append(f"{gc:+5.2f}{'△' if abs(gc - gs) < 0.25 else ('○' if gc > gs else '×')}")
        print(f"  {k + 1}台目  {gs:+5.2f}   " + "   ".join(cells))

    print("\n=== 5b. ミスありの過去車が混ざるとき(5周の差。秒。代償 0%)===")
    mixes = [("4台ともクリーン", [None] * 4),
             ("2台目と4台目が落下の入口でミス", [None, S0["G1"] + 5, None, S0["G1"] + 5]),
             ("1台目と3台目が落下の入口でミス", [S0["G1"] + 5, None, S0["G1"] + 5, None]),
             ("4台とも落下の入口でミス", [S0["G1"] + 5] * 4),
             ("4台とも切り通しでミス", [S0["D"] + 5] * 4)]
    for name, ms in mixes:
        gl = solo["total"] - best_race("CCCC", miss=ms)["total"]
        gb = solo["total"] - best_race("SSSS", miss=ms)["total"]
        bm = best_plan(miss=ms)
        print(f"  {name:<22} 全部連結 {gl:+5.2f} / 全部弾く {gb:+5.2f} / 総当たりの最良 {solo['total'] - bm['total']:+5.2f}(作戦 {bm['plan']}。スマッシュ {bm['smashes']} 回・連結 {bm['links']} 回)")

    print("\n=== 6. 時代ごと(5周とも同じ時代で走ったと仮定。代償 0%)===")
    for (eid, name, mla, mlo, vm) in T.ERAS:
        e = (mla, mlo, vm)
        s0 = best_race(NONE, era=e); b_ = best_race("SSSS", era=e)
        c0_ = best_race("CCCC", era=e); d0_ = best_race("CCCC", era=e, release=DROP, after="relink")
        i0_ = best_race("CCCC", era=e, release=DROP, after="cash")
        print(f"  {name:<22} 単独 {s0['total']:6.2f} 秒 / 全部弾く {s0['total'] - b_['total']:+5.2f} / 全部連結(最後まで) {s0['total'] - c0_['total']:+5.2f} / 全部連結(落下で切れ橋から) {s0['total'] - d0_['total']:+5.2f}"
              f" / 全部連結(落下で切れたら弾く) {s0['total'] - i0_['total']:+5.2f}")

    print("\n=== 7. 干渉の点(LIVE)。順位には使わず、称号と解放に使う ===")
    print("  連結の点は、連結したまま前へ進んだ距離で数える(100 m ごとに 1台 40 / 2台 100 / 3台 240 / 4台 320 点)。止まっても、ゆっくり走っても増えない")
    r1 = simulate("CCCC", use_nitro=False)
    full = live_points(r1["dist"])
    print(f"  全部連結を最後まで(1周): 連結 {full:.0f} + ワープ 1000 + 3台以上でワープ 1000 = {full + 2000:.0f} 点")
    print(f"  1周の天井(ゲートを出た瞬間から4台連結と仮定): {LIVE_PT[4] * TOTAL / 100:.0f} + 2000 = {LIVE_PT[4] * TOTAL / 100 + 2000:.0f} 点")
    print(f"  全部スマッシュ(1周): 300 × 4 = 1200、4台すべて弾くと ×1.5 で 1800 + ワープ 1000 = {1800 + 1000} 点")

    print("\n=== 8. 値を変えたとき(5周の差。秒。入れ替わり点 = 全部連結(最後まで)が全部弾くと並ぶ代償)===")
    def knob(label):
        s_ = best_race(NONE)["total"]
        b = s_ - best_race("SSSS")["total"]
        vals = [(i / 1000, s_ - best_race("CCCC", line_loss=i / 1000)["total"]) for i in range(0, 61, 5)]
        c = vals[0][1]
        d = s_ - best_race("CCCC", release=DROP, after="relink")["total"]
        x = "この範囲には無い"
        if c < b:
            x = "代償 0% でも弾くが上"
        else:
            for (l0, g0), (l1, g1) in zip(vals, vals[1:]):
                if g0 >= b > g1:
                    x = f"約 {(l0 + (l1 - l0) * (g0 - b) / (g0 - g1)) * 100:.1f} %"
                    break
        print(f"  {label:<24} 全部弾く {b:+5.2f} / 全部連結(最後まで) {c:+5.2f} / 全部連結(落下で切れ橋から) {d:+5.2f} / 入れ替わり点 {x}")
    keep_d, keep_p, keep_s = P["DRAIN"], P["PREMIUM"], dict(P["SLIP"])
    knob("今の値")
    for prem in (1.10, 1.25, 1.50):
        P["PREMIUM"] = prem
        knob(f"弾く倍率 {prem:.2f}")
    P["PREMIUM"] = keep_p
    for mul in (0.5, 1.5, 2.0):
        P["SLIP"] = {k: v * mul for k, v in keep_s.items()}
        knob(f"スリップを {mul:.1f} 倍")
    P["SLIP"] = keep_s
    for drain in (20.0, 40.0):
        P["DRAIN"] = drain
        knob(f"渡す秒数 {drain:.0f}")
    P["DRAIN"] = keep_d
