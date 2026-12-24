# -*- coding: utf-8 -*-
"""PARADOX RALLY 88: 収支の検算。
連結(トレイン)・スマッシュ・見送りで「何秒の得か」を、track.py の骨格の上で数える。
実行: python balance.py [節の番号 ...](番号を省くと全部。全部だと数分かかる)
数値はすべて仮。

進め方(ゲームと同じ、毎秒 60 回の更新)
  1回の中の順番は docs/features/driving/design.md の「1回の計算の順序」、
  過去車が持つ値・状態・動き方は docs/features/past-cars/design.md の「状態と動き」と同じにしてある。
    1 入力(ニトロ、狙い)  2 自車を動かす  3 ゲート  4 事故(この計算では起きない)  5 過去車を動かす
    6 消える地点  7 接触(スマッシュ)  8 列が切れる  9 届く・待つ・連結・通り過ぎる・現れ直す  10 エネルギー
  - 入力は、前の回が終わった時点の状態で決める(狙いも、その時点の位置で決まる)
  - 時間は、過ぎた分(1/60 秒)だけを数える。待ち時間は届いた次の回から、エネルギーは回の始めに連結していた過去車から
  - 射程・消える地点・接触は、どれも過去車の「位置」(コース上の絶対位置)1つから判定する

この計算が守る規則
- 過去車は1周に4台。1台ごとにニトロ1本ぶんのエネルギーを持つ
- 過去車はコース上の位置を持つ。未連結の過去車は、自車が進んだ距離の 90% だけ進む(自車から見ると、1 m 進むごとに 0.10 m 近づく)
- 届く: 列の先頭(列が無ければ自車)の前方、車間 GAP m(先に並んだ過去車がいれば、その分だけ前)に着いたとき。
  周の始めの位置は「前の過去車をすべて連ねたときに、地点 REACH で届く」ように置く。前に連ねなかった過去車が1台あるごとに、届くのが 10 × GAP m 遅れる
- 並ぶ: 届いたとき、自車が合っていれば、距離を保って待つ。LINK_T 秒で連結。ニトロが効いている間・列が切れてから RELINK 秒は数えない
- 通過中: 届いたとき、合っていなければ、そのまま近づいて横を通り過ぎる。列の先頭(無ければ自車)より前にいるうちに合わせ直せば、その場で並ぶ
- 連結中の過去車は、1台あたり DRAIN 秒かけてエネルギーをゲージへ渡す。連結数に応じて最高速と加速が上がる
- 通り過ぎた過去車は、REAPPEAR_T 秒後に列の先頭(無ければ自車)の REAPPEAR_D m 前方へ現れ直す(1周に各車 REAPPEAR_MAX 回まで)。
  そこから車間より近くにほかの未連結の過去車がいるときは、その過去車の車間ぶん前方へずらす
- スマッシュ: 未連結の過去車が、列の先頭(無ければ自車)の前方 RANGE m 以内にいるときにニトロを焚くと、いちばん近い1台が狙いになり、
  TARGET_V m/s で近づいて当たる(中心どうしが CONTACT m)。残りのエネルギー × PREMIUM がゲージへ戻り、その過去車はこの周は消える
- 列が切れる: 列の主のラインから外れたまま GRACE 秒。切れた過去車は未連結に戻り、その位置からまた近づく
- ミスありの過去車は、記録でミスした地点を過ぎていて、一度は届いたことがあるときに消える(届く前には消えない)
- ゲージは3本まで。あふれた分は捨てる。レース開始時に1本。ゲートで過去車は入れ替わる

この計算が扱わないもの(試遊で測る)
- 左右の動き。「合っている / 外れている」は区間ごとに与える。障害物、クラッシュ、狙いを外すこと、プッシュは起きない
- 列の主のラインに合わせる代償。line_loss(連結中のコーナーの限界速度を何割落とすか)を仮に置いた感度としてだけ見る
- ニトロの長さは 107 回(1.783 秒)に丸める
"""
import math, sys
import track as T

MPH = T.MPH
X, Y, O, PTS, TOTAL = T.build()
IDS = [c["id"] for c in O]
S0 = {c["id"]: sum(k["L"] for k in O[:i]) for i, c in enumerate(O)}
LEN = {c["id"]: c["L"] for c in O}
ERA80 = (0.80, 0.80, 1.0)
HZ = 60
DT = 1.0 / HZ
N = len(PTS)
SEG0 = [p["s"] - p["ds"] / 2 for p in PTS]            # 1 m 区切りの始点
SEG_DS = [p["ds"] for p in PTS]
SEG_GRADE = [p["grade"] for p in PTS]
SEG_STRAIGHT = [p["R"] == 0 for p in PTS]
SEG_ID = [p["id"] for p in PTS]
SEG_IN0 = [S0[p["id"]] for p in PTS]
SEG_END = [S0[p["id"]] + LEN[p["id"]] for p in PTS]

P = dict(
    SLIP={0: 0.00, 1: 0.02, 2: 0.04, 3: 0.08, 4: 0.10},   # 連結数ごとの最高速と加速の上乗せ
    DRAIN=30.0,                                           # 1台のエネルギーを渡し終えるまでの秒
    PREMIUM=1.00,                                         # スマッシュで戻る量の倍率(1.0 = 残りのエネルギーがそのまま戻る)
    GAUGE_MAX=3.0, SEED=1.0,
    GAP=12.0,                                             # 車間 m(車の中心どうし。速度によらない)
    LINK_T=0.44,                                          # 連結までに待つ秒
    KAPPA=0.10,                                           # 未連結の過去車は、自車が 1 m 進むごとに KAPPA m 近づく
    REACH=[300.0, 370.0, 530.0, 650.0],                   # 前の過去車をすべて連ねたときに、届く地点(ゲートからの m)
    RANGE=25.0,                                           # スマッシュの射程 m
    TARGET_V=15.0,                                        # 狙いになった過去車が近づく速さ m/s
    CONTACT=4.5,                                          # 接触とみなす中心どうしの距離 m(車1台ぶん)
    GRACE=1.0,                                            # ラインから外れて列が切れるまでの秒
    RELINK=2.0,                                           # 列が切れてから連結し直せるまでの秒
    REAPPEAR_T=6.0, REAPPEAR_D=30.0, REAPPEAR_MAX=2,      # 現れ直し: 秒、前方 m、1周に各車の回数
    NO_REAPPEAR=150.0,                                    # ゲートの手前この距離からは現れ直さない
    SMASH_DV=2.0,                                         # ニトロなしの接触(プッシュ)で失う速度 m/s
    MISS_PENALTY=3.0, MISS_EXIT=50.0,                     # 88 未達: 加算の秒、次の周の出口速度 mph
)
NITRO_N = round(T.NITRO_T * HZ)                           # ニトロが効く回数(107 回)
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

def ticks(sec):
    """秒を、更新の回数に直す(その秒数に達する最初の回)。0.44 秒は 27 回、1.0 秒は 60 回。"""
    return int(math.ceil(sec * HZ - 1e-9))

def set_hz(hz):
    """1秒あたりの更新の回数を差し替える。ゲームは毎秒 60 回。刻みを細かくしても結果が変わらないかを見るとき(checks.py)にだけ使う。"""
    global HZ, DT, NITRO_N
    HZ = hz; DT = 1.0 / hz; NITRO_N = round(T.NITRO_T * hz)

def start_pos(i):
    """周の始め(自車がゲートを出た瞬間)の、i 台目(0 始まり)の位置。前の過去車をすべて連ねたとき、地点 REACH[i] で届く。"""
    return (i + 1) * P["GAP"] + P["KAPPA"] * P["REACH"][i]

def reach_point(i, unlinked_ahead=0):
    """i 台目(0 始まり)が届く地点。前にいる過去車のうち、連ねなかった台数ぶんだけ遅れる。"""
    return P["REACH"][i] + unlinked_ahead * P["GAP"] / P["KAPPA"]

def smash_time_loss(v=30.0, dv=None):
    """ニトロなしで当てたとき(プッシュ)。速度 v で dv 失い、加速で取り戻すまでの遅れ = dv * t_rec / 2 / v。"""
    dv = P["SMASH_DV"] if dv is None else dv
    a = T.CAR["a0"] * (1 - (v / T.CAR["vtop"]) ** 2)
    t_rec = dv / a
    return (dv * t_rec / 2) / v, a, t_rec

_GRIP, _ENV, _LAPS = {}, {}, {}

def _grips(era):
    key = (era[0], era[1], era[3] if len(era) > 3 else None)
    if key not in _GRIP:
        _GRIP[key] = T.grips(PTS, era[0], era[1], key[2])
    return key, _GRIP[key]

def _knobs():
    return (tuple(sorted(P["SLIP"].items())), P["DRAIN"], P["PREMIUM"], P["GAUGE_MAX"], P["GAP"], P["LINK_T"], P["KAPPA"], tuple(P["REACH"]),
            P["RANGE"], P["TARGET_V"], P["CONTACT"], P["GRACE"], P["RELINK"], P["REAPPEAR_T"], P["REAPPEAR_D"], P["REAPPEAR_MAX"],
            P["NO_REAPPEAR"], T.CAR["a0"], T.CAR["vtop"], T.V88, HZ)

def _state(done, cars, train, queue, bars, nit, off, lock):
    """record に入れる状態。done = 終わった回数。絶対の回で持つ値(back、lock)は、残りの回数に直す。"""
    return dict(cars=[dict(state=c["st"], pos=c["s"], wait=c["wait"], energy=c["energy"], respawns=c["re"], miss_at=c["miss"],
                           arrived=c["arrived"], back_in=max(0, c["back"] - done)) for c in cars],
                train=[c["k"] for c in train], queue=[c["k"] for c in queue],
                gauge=bars, nitro_left=nit, off=off, relink_in=max(0, lock - done))

def simulate(plan="CCCC", bars0=0.0, era=ERA80, line_loss=0.0, release=(), after="relink", miss=None, n_fixed=None,
             policy=DEFAULT_POLICY, use_nitro=True, free=None, last_lap=False, v_start=None, log=None, trace=None, script=None, record=None):
    """1周を、毎秒 60 回の更新で走る。
    plan: 4台それぞれの扱い。'C'=連結する / 'S'=弾く(smash_on の直線で射程に入ったら焚く。それまでは合わせない)
          / 'X'=弾く(射程に入ったらどこでもすぐ焚く)/ '-'=見送る / '.'=その過去車はいない(1台だけを比べるとき用)。
          列を保っている間に届いた過去車は、扱いに関係なく列に加わる(規則どおり)。
          射程に未連結の過去車がいる間は、ふつうのニトロを焚かない(焚けば、規則どおりその過去車を弾いてしまうため)
    line_loss: 連結中、コーナーの限界速度を何割落とすか(仮に置く感度。ブレーキの逆算にも入れる)
    release: この区間ではラインに合わせない(合わせられない)。GRACE 秒で列が切れる
    after: 列が切れたあと。'relink'=区間を出たらまた合わせる / 'cash'=切れた過去車を弾く('S' 扱い)/ 'lose'=この周はもう合わせない
    miss: 4台それぞれの、記録でミスした地点(ゲートからの m)。None はクリーン
    n_fixed: 連結数を1周固定する(スリップだけを測る式の確認用。過去車は出さない)
    free: 直線の id を渡すと、方針を無視して、その直線であるだけ焚く(1本の価値を測るとき用)
    log: リストを渡すと、出来事(秒、位置、区間、内容)を入れる
    trace: リストを渡すと、1回ごとの (回, 自車の位置, 速度, 連結数, [(状態, 位置, 待ちの回数, 残り)…], ゲージ) を入れる
    script: {回: 'nitro'} を渡すと、方針を使わず、その回にだけニトロを押す(更新順の確かめ用)
    record: リストを渡すと、周の始めの状態と、1回ごとの入力・状態を入れる(形は trace.py の先頭)
    """
    cacheable = log is None and trace is None and script is None and record is None
    gkey, (la, lo) = _grips(era)
    if cacheable:
        key = (plan, round(bars0, 9), gkey, era[2], line_loss, tuple(release), after, tuple(miss) if miss else None, n_fixed,
               policy, use_nitro, free, last_lap, None if v_start is None else round(v_start, 9), _knobs())
        hit = _LAPS.get(key)
        if hit is not None:
            return hit
    pol = dict(POLICIES[policy])
    if last_lap:
        pol.update(pol.get("last", {}))
    G_, K_, RNG, TV, CT = P["GAP"], P["KAPPA"], P["RANGE"], P["TARGET_V"], P["CONTACT"]
    LINK_N, GRACE_N, RELINK_N, BACK_N = ticks(P["LINK_T"]), ticks(P["GRACE"]), ticks(P["RELINK"]), ticks(P["REAPPEAR_T"])
    DRAIN_DT = DT / P["DRAIN"]
    A0, DRAG, GK, GB, GG, NV, NA = T.CAR["a0"], T.DRAG_OVER, T.G * T.K_TRAC, T.G * T.K_BRAKE, T.G, T.NITRO_V, T.NITRO_A
    SLIP, GMAX, PREM = P["SLIP"], P["GAUGE_MAX"], P["PREMIUM"]
    cars = []
    for i in range(len(P["REACH"])):
        pl = plan[i] if i < len(plan) else '-'
        c = dict(k=i, st='app', s=start_pos(i), wait=0, energy=1.0, re=P["REAPPEAR_MAX"], miss=(miss[i] if miss else None),
                 arrived=False, back=0, plan=pl, fresh=False)
        if n_fixed is not None or pl == '.':
            c["st"] = 'gone'; c["energy"] = 0.0
        cars.append(c)
    has_smash = any(ch in ('S', 'X') for ch in plan) or after == "cash"
    any_miss = any(c["miss"] is not None for c in cars)
    train, queue = [], []                         # train = 連結中(先頭の要素が列の主)。queue = 並んで待っている(近い順)
    bars, wasted, lost = bars0, 0.0, 0.0
    nit = used = smashes = links = passes = breaks = over = 0
    linked_n = n3_n = failed_n = off = lock = 0
    gave_up = False
    fired = {}
    dist = [0.0] * 5
    vtop0 = T.CAR["vtop"] * era[2]
    s, v, tick, k = 0.0, min(T.V88 if v_start is None else v_start, 99.0), 0, 0
    lap = vgate = None
    dirty, quiet = True, False                    # quiet = どの過去車も「連結」か「消えた」(過去車の状態を進める手順を飛ばせる)
    cm_now = vlim = env = env2 = None

    def ev(pos, text):
        if log is not None:
            log.append(((tick + 1) * DT, pos, SEG_ID[k], text))

    if record is not None:
        record.append(_state(0, cars, train, queue, bars, nit, off, lock))
    while True:
        while k + 1 < N and SEG0[k + 1] <= s:
            k += 1
        sid = SEG_ID[k]
        aligned = (not gave_up) and (sid not in release)
        n = len(train)
        if record is not None:
            fit, used0 = [aligned and c["plan"] == 'C' for c in cars], used
        if dirty:
            quiet = True
            for c in cars:
                if c["st"] != 'link' and c["st"] != 'gone':
                    quiet = False
                    break
            dirty = False
        # ---- 1. 入力(前の回が終わった時点の状態で決める)
        if use_nitro and nit <= 0:
            near = None
            if not quiet:
                head = s + n * G_
                dmin = RNG + 1e-9
                for c in cars:
                    cs = c["st"]
                    if cs == 'app' or cs == 'wait' or cs == 'pass':
                        d = c["s"] - head
                        if 0.0 < d < dmin:
                            near, dmin = c, d
            if bars >= 1 - 1e-9:
                s_in = s - SEG_IN0[k]; remain = SEG_END[k] - s
                straight = SEG_STRAIGHT[k] and s_in >= 3 and remain >= 40
                fire = None
                if script is not None:
                    if script.get(tick) == 'nitro':
                        fire = near if near is not None else "plain"
                elif free is not None:
                    if sid == free and straight:
                        fire = "plain"
                elif near is not None:
                    if near["plan"] == 'X' or (near["plan"] == 'S' and straight and sid in pol["smash_on"]):
                        fire = near
                    # 射程に過去車がいる間は、ふつうのニトロを焚かない(焚けば、その過去車を弾いてしまう)
                elif SEG_STRAIGHT[k] and s_in >= 3:
                    if straight and sid in pol["on"] and fired.get(sid, 0) < pol["quota"].get(sid, 1):
                        pending = False
                        if not quiet:
                            for c in cars:
                                if (c["plan"] == 'S' or c["plan"] == 'X') and c["st"] in ('app', 'wait', 'pass', 'behind'):
                                    pending = True
                                    break
                        # 弾く作戦では、次に弾くための1本を残す(最終周は、弾く相手が残っている間だけ)
                        reserve = 1.0 if (pending or (has_smash and not last_lap)) else 0.0
                        if bars - 1 >= reserve + pol["keep"].get(sid, 0) - 1e-9:
                            fire = "plain"
                    if fire is None and bars >= GMAX - 0.05 and remain >= 20:
                        fire = "plain"                  # あふれそうなら、どの直線でも1本使う(捨てるよりまし)
                if fire is not None:
                    bars -= 1; nit = NITRO_N; used += 1
                    if fire == "plain":
                        fired[sid] = fired.get(sid, 0) + 1
                        ev(s, f"ニトロ(残り {bars:.2f} 本)")
                    else:
                        if fire["st"] == 'wait':
                            queue.remove(fire)
                        fire["st"] = 'tgt'; fire["wait"] = 0
                        ev(s, f"ニトロで {fire['k'] + 1}台目を狙う({dmin:.1f} m 先。残り {bars:.2f} 本)")
            elif script is None and free is None and near is not None and (near["plan"] == 'S' or near["plan"] == 'X'):
                failed_n += 1                           # 弾きたい過去車が射程にいるのに、ゲージが1本に足りない
        # ---- 2. 自車を動かす
        n_move = n if n_fixed is None else n_fixed
        vm = am = 1.0 + SLIP[n_move if n_move < 4 else 4]
        nitro_on = nit > 0
        if nitro_on:
            vm *= NV; am *= NA
            nit -= 1
        cm = 1.0 - line_loss if (n_move > 0 and line_loss > 0) else 1.0
        if cm != cm_now:
            ek = (gkey, cm)
            if ek not in _ENV:
                vl_, en_ = T.envelope(PTS, la, lo, cm)
                _ENV[ek] = (vl_, en_, [x * x for x in en_] + [99.0 * 99.0])
            vlim, env, env2 = _ENV[ek]
            cm_now = cm
        vt = vtop0 * vm
        a = A0 * am * (1 - (v / vt) ** 2) if v < vt else -DRAG * (v / vt - 1)
        cap = lo[k] * GK * am
        if a > cap:
            a = cap
        vn = v + (a - GG * SEG_GRADE[k]) * DT
        if vn < 1.0:
            vn = 1.0
        sn = s + (v + vn) * 0.5 * DT
        # ---- 3. ゲート(通った回は、この先を行わない。時刻と速度は、前後の回から補間する)
        if sn >= TOTAL:
            f = (TOTAL - s) / (sn - s)
            lap = (tick + f) * DT
            vgate = v + (vn - v) * f
            dist[n_move if n_move < 4 else 4] += TOTAL - s
            break
        k2 = k
        while k2 + 1 < N and SEG0[k2 + 1] <= sn:
            k2 += 1
        e0 = env2[k2]
        ee = e0 + (env2[k2 + 1] - e0) * (sn - SEG0[k2]) / SEG_DS[k2]      # ブレーキで間に合う上限(節の間は、速度の2乗を直線でつなぐ)
        if vn * vn > ee:                                # ブレーキ。踏めるのは全力ぶんまで
            e = math.sqrt(ee)
            b = lo[k] * GB + 1.0 + GG * SEG_GRADE[k]
            vb = v - (b if b > 0.5 else 0.5) * DT
            vn = e if e > vb else vb
            sn = s + (v + vn) * 0.5 * DT
            if vb > e + 0.01 and vn > vlim[k2] + 0.01:
                over += 1                               # ブレーキが間に合わず、コーナーの限界を超えた回
        dM = sn - s
        # ---- 4. クラッシュ・落下・復帰(この計算では起きない)
        # ---- 5. 過去車を動かす(状態は変えない)
        if not quiet:
            for c in cars:
                cs = c["st"]
                if cs == 'app' or cs == 'pass':
                    c["s"] += (1.0 - K_) * dM
                elif cs == 'wait':
                    c["s"] += dM
                elif cs == 'tgt':
                    c["s"] += dM - TV * DT
        if n:
            x = sn
            for c in train:
                x += G_
                c["s"] = x
        # ---- 6. 消える地点(ミスあり。届いたことがある過去車だけ)
        if any_miss:
            linked_before = len(train)
            for c in cars:
                if c["miss"] is not None and c["arrived"] and c["s"] >= c["miss"] and c["st"] != 'gone' and c["st"] != 'behind':
                    if c["st"] == 'link':
                        train.remove(c)
                    elif c["st"] == 'wait':
                        queue.remove(c)
                    lost += c["energy"]
                    ev(sn, f"{c['k'] + 1}台目がミス地点で消える(位置 {c['s']:.1f} m。残り {c['energy']:.2f} 本を失う)")
                    c["st"] = 'gone'; c["energy"] = 0.0
                    dirty = True
            if len(train) != linked_before:             # 列の順番が詰まる。この先の判定は、この回から新しい位置を使う
                x = sn
                for c in train:
                    x += G_
                    c["s"] = x
        linked_now = 0
        if not quiet:
            # ---- 7. 接触(狙いに当たればスマッシュ)
            head = sn + len(train) * G_
            for c in cars:
                if c["st"] == 'tgt' and c["s"] - head <= CT:
                    got = c["energy"] * PREM
                    room = GMAX - bars
                    if got > room:
                        wasted += got - room
                        bars = GMAX
                    else:
                        bars += got
                    smashes += 1
                    ev(sn, f"{c['k'] + 1}台目をスマッシュ(位置 {c['s']:.1f} m。+{got:.2f} 本 → {bars:.2f} 本)")
                    c["st"] = 'gone'; c["energy"] = 0.0
                    dirty = True
        # ---- 8. 列が切れる(外れたまま GRACE 秒)
        if train and not aligned:
            off += 1
            if off >= GRACE_N:
                ev(sn, f"列が切れる({len(train)} 台)")
                for c in train:
                    c["st"] = 'app'; c["wait"] = 0
                    if after == "cash":
                        c["plan"] = 'S'
                for c in queue:
                    c["st"] = 'app'; c["wait"] = 0
                train.clear(); queue.clear()
                breaks += 1; lock = tick + 1 + RELINK_N; off = 0
                if after == "lose":
                    gave_up = True
                dirty = True; quiet = False
        else:
            off = 0
        # ---- 9. 状態を進める(届く、待つ、連結、通り過ぎる、現れ直す)
        if not quiet:
            n = len(train)
            head = sn + n * G_
            apps = [c for c in cars if c["st"] == 'app']
            if apps:
                if len(apps) > 1:
                    apps.sort(key=lambda c: c["s"])
                for c in apps:
                    if c["s"] > head + G_ * (len(queue) + 1) + 1e-9:
                        break
                    if not c["arrived"]:
                        ev(sn, f"{c['k'] + 1}台目が届く")
                    c["arrived"] = True
                    if n > 0 or (aligned and c["plan"] == 'C'):
                        c["st"] = 'wait'; c["wait"] = 0; c["fresh"] = True; queue.append(c)
                    else:
                        c["st"] = 'pass'
            for c in cars:
                if c["st"] == 'pass':
                    if c["s"] - sn <= 0.0:
                        c["st"] = 'behind'; c["back"] = tick + 1 + BACK_N; passes += 1
                        ev(sn, f"{c['k'] + 1}台目が通り過ぎる")
                    elif c["s"] > head and (n > 0 or (aligned and c["plan"] == 'C')):
                        c["st"] = 'wait'; c["wait"] = 0; c["fresh"] = True      # 列の先頭より前にいるうちに条件がそろえば、その場で並ぶ
                        queue.append(c); queue.sort(key=lambda q: q["s"])
            if queue:
                if n == 0:
                    for c in queue[:]:
                        if not (aligned and c["plan"] == 'C'):
                            c["st"] = 'pass'; c["wait"] = 0; queue.remove(c)
                if queue:
                    c = queue[0]
                    # 待ち時間は、届いた次の回から。ニトロが効いていた回・外れていた回・連結し直せない間は数えない。連結は1回に1台
                    if not c["fresh"] and not nitro_on and aligned and tick >= lock:
                        c["wait"] += 1
                        if c["wait"] >= LINK_N:
                            queue.pop(0)
                            c["st"] = 'link'; train.append(c); links += 1; linked_now = 1
                            c["s"] = sn + len(train) * G_
                            ev(sn, f"{c['k'] + 1}台目が連結({len(train)} 台)")
                    for c in queue:
                        c["fresh"] = False
            head = sn + len(train) * G_
            for c in cars:
                if c["st"] == 'behind' and tick + 1 >= c["back"]:
                    if c["re"] > 0 and sn < TOTAL - P["NO_REAPPEAR"]:
                        pos = head + P["REAPPEAR_D"]
                        for x in sorted(o["s"] for o in cars if o is not c and o["st"] in ('app', 'wait', 'pass', 'tgt')):
                            if abs(x - pos) < G_ - 1e-9:    # ほかの未連結の過去車と車間より近いときは、その車間ぶん前方へずらす
                                pos = x + G_
                        c["st"] = 'app'; c["re"] -= 1; c["wait"] = 0; c["s"] = pos
                        ev(sn, f"{c['k'] + 1}台目が現れ直す({P['REAPPEAR_MAX'] - c['re']} 回目)")
                    else:
                        c["st"] = 'gone'
            dirty = True
        # ---- 10. エネルギー(回の始めに連結していた過去車から、1/60 秒ぶん)
        m = len(train) - linked_now
        if m > 0:
            for j in range(m):
                c = train[j]
                e_ = c["energy"]
                if e_ > 0.0:
                    d = e_ if e_ < DRAIN_DT else DRAIN_DT
                    c["energy"] = e_ - d
                    room = GMAX - bars
                    if d > room:
                        wasted += d - room
                        d = room
                    bars += d
        if n_move > 0:
            linked_n += 1
            if n_move >= 3:
                n3_n += 1
        dist[n_move if n_move < 4 else 4] += dM
        if trace is not None:
            trace.append((tick, sn, vn, len(train), [(c["st"], c["s"], c["wait"], c["energy"]) for c in cars], bars))
        if record is not None:
            record.append({"in": dict(progress=sn, d=dM, fit=fit, in_band=aligned, nitro=used > used0),
                           "out": _state(tick + 1, cars, train, queue, bars, nit, off, lock)})
        s, v = sn, vn
        tick += 1

    res = dict(lap=lap, gate=vgate / MPH, ok=vgate >= T.V88, used=used, bars=bars, linked=linked_n * DT, n3=n3_n * DT,
               n_gate=len(train), smashes=smashes, wasted=wasted, left=sum(c["energy"] for c in cars), lost=lost, dist=dist,
               breaks=breaks, failed=failed_n * DT, links=links, passes=passes, over=over, ticks=tick)
    if cacheable:
        _LAPS[key] = res
    return res

def race(plan="CCCC", laps=5, fail=(), **kw):
    """5周。ゲージは周をまたいで持ち越す。開始時に SEED 本。88 に届かなかった周は、加算と、ゲージ 0、遅い出口。
    fail: わざと未達にする周の番号(0 始まり)。その周は、ゲージを残す必要が無いので、最終周と同じ使い方(使い切る)で走る。"""
    bars, tot, v0 = P["SEED"], 0.0, None
    acc = dict(used=0, n3=0.0, linked=0.0, wasted=0.0, smashes=0, breaks=0, failed=0.0, miss88=0, over=0, links=0, lost=0.0,
               dist=[0.0] * 5, laps=[])
    for i in range(laps):
        r = simulate(plan, bars0=bars, last_lap=(i == laps - 1 or i in fail), v_start=v0, **kw)
        t = r["lap"]; bars = r["bars"]; v0 = None
        if not r["ok"] or i in fail:
            t += P["MISS_PENALTY"]; bars = 0.0; v0 = P["MISS_EXIT"] * MPH; acc["miss88"] += 1
        tot += t; acc["laps"].append(t)
        for key in ("used", "n3", "linked", "smashes", "breaks", "failed", "over", "links", "lost"):
            acc[key] += r[key]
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
LIVE_PT = {1: 0.4, 2: 1.0, 3: 2.4, 4: 3.2}      # 干渉の点: 連結したまま 1 m 進むごとの点(100 m で 40 / 100 / 240 / 320)
NONE = "...."                                   # 過去車がいない(比べる相手。「単独」)
SEARCH = [a + b + c + d for a in "CS" for b in "CS" for c in "CSX" for d in "CSX"]   # 作戦の総当たり(36通り)
READ = 0.5                                      # これより小さい差は、優劣として読まない(秒。5周)

def live_points(dist):
    """連結の点。進んだ距離に比例して足し、端数は周の終わりに1回だけ切り捨てる。"""
    return int(sum(LIVE_PT[k] * dist[k] for k in (1, 2, 3, 4)))

def best_plan(plans=None, **kw):
    """作戦を総当たりして、5周が最も速いものを返す。"""
    best = None
    for pl in (plans or SEARCH):
        r = best_race(pl, **kw)
        if best is None or r["total"] < best["total"]:
            best = r; best["plan"] = pl
    return best

def show(lg, limit=None):
    for (t, s, sid, tx) in (lg if limit is None else lg[:limit]):
        print(f"    {t:6.2f} 秒 {s:6.1f} m {sid:<3} {tx}")

def mark(link, smash):
    """連結と弾くの差の読み方。READ 秒未満は △(優劣として読まない)。"""
    return '△' if abs(link - smash) < READ else ('○' if link > smash else '×')

if __name__ == "__main__":
    want = set(sys.argv[1:])
    def on(tag):
        return not want or tag in want
    base = simulate(NONE, use_nitro=False)
    L0 = base["lap"]
    solo = best_race(NONE)

    if on("0"):
        tsec, lap_m = section_times()
        print("=== 0. 前提 ===")
        print(f"骨格 {TOTAL:.0f} m / 1970-80年代 / 過去車がいない・ニトロなしの1周 {L0:.2f} 秒({base['ticks']} 回の更新と、ゲートまでの端数)/ ゲート {base['gate']:.1f} mph")
        print(f"  同じ1周を 1 m 刻みで進めると {lap_m:.2f} 秒(コースの区間表の値)。毎秒 60 回との差 {L0 - lap_m:+.3f} 秒。この控えの秒は、すべて毎秒 60 回の値")
        loss, a, trec = smash_time_loss()
        print(f"ニトロなしの接触(プッシュ)で失う分: 30 m/s で {P['SMASH_DV']} m/s 失う → 加速 {a:.2f} m/s2 で {trec:.2f} 秒で戻る → {P['SMASH_DV']}×{trec:.2f}/2/30 = {loss:.3f} 秒")
        vmax = T.CAR["vtop"] * (1 + P["SLIP"][4]) * T.NITRO_V
        print(f"車間 {P['GAP']:.0f} m(速度によらない)。88 mph で {P['GAP'] / T.V88:.2f} 秒ぶん、切り通しの 33 mph で {P['GAP'] / (33 * MPH):.2f} 秒ぶん。4台の列の長さ {4 * P['GAP']:.0f} m")
        print(f"未連結の過去車が近づく速さ: 自車の速度 × {P['KAPPA']}。88 mph で {T.V88 * P['KAPPA']:.2f} m/s、素の最高速 {T.CAR['vtop'] / MPH:.0f} mph で {T.CAR['vtop'] * P['KAPPA']:.2f} m/s、"
              f"4台連結のニトロ中の最大 {vmax / MPH:.0f} mph で {vmax * P['KAPPA']:.2f} m/s。上限は置かない")
        print("ゲートを出た瞬間の位置(自車の前方): " + " / ".join(f"{i + 1}台目 {start_pos(i):.0f} m" for i in range(4)))
        print("届く地点(ゲートからの m)。前にいる過去車のうち、連ねなかった台数ごと:")
        for u in range(4):
            cells = [f"{i + 1}台目 {reach_point(i, u):.0f}(区間 {next(j for j in reversed(IDS) if S0[j] <= reach_point(i, u))})" if u <= i and reach_point(i, u) < TOTAL
                     else (f"{i + 1}台目 —" if u > i else f"{i + 1}台目 届かない") for i in range(4)]
            print(f"  連ねなかった {u} 台: " + " / ".join(cells))
        print(f"  1台あたりの遅れ = 車間 {P['GAP']:.0f} m ÷ {P['KAPPA']} = {P['GAP'] / P['KAPPA']:.0f} m。届いてから横に並ぶまでも、同じ {P['GAP'] / P['KAPPA']:.0f} m")
        print(f"スマッシュの射程 {P['RANGE']:.0f} m に入るのは、列の先頭が変わらない間は、届く地点の {(P['RANGE'] - P['GAP']) / P['KAPPA']:.0f} m 手前"
              f"(前の過去車が連結して列の先頭が前へ移ると、その回に入ることがある。0b)。"
              f"現れ直した過去車(前方 {P['REAPPEAR_D']:.0f} m)が届くのは、{(P['REAPPEAR_D'] - P['GAP']) / P['KAPPA']:.0f} m 先")
        print(f"狙いが当たるまで: {P['RANGE']:.0f} m 先で最長 {(P['RANGE'] - P['CONTACT']) / P['TARGET_V']:.2f} 秒、並ぶ位置({P['GAP']:.0f} m 先)で {(P['GAP'] - P['CONTACT']) / P['TARGET_V']:.2f} 秒"
              f"(接触は中心どうしが {P['CONTACT']} m。列が変わらないとき)")
        print(f"回数への丸め: 連結の待ち {P['LINK_T']} 秒 = {ticks(P['LINK_T'])} 回 / ニトロ {T.NITRO_T} 秒 = {NITRO_N} 回 / 外れていてよい {P['GRACE']} 秒 = {ticks(P['GRACE'])} 回"
              f" / 連結し直せない {P['RELINK']} 秒 = {ticks(P['RELINK'])} 回 / 現れ直し {P['REAPPEAR_T']} 秒 = {ticks(P['REAPPEAR_T'])} 回")

        print("\n=== 0b. 過去車が届く時刻と、連結する時刻(規則どおりに動かした結果。ニトロなし)===")
        for name, plan in (("全部連結する", "CCCC"), ("全部見送る", "----")):
            print(f"  [{name}]")
            for (eid, ename, mla, mlo, vm) in T.ERAS:
                if eid not in ("ancient", "y1980", "farfut"):
                    continue
                lg = []
                r = simulate(plan, era=(mla, mlo, vm), use_nitro=False, log=lg)
                arr = [(t, s, sid, tx) for (t, s, sid, tx) in lg if "届く" in tx]
                lnk = [(t, s, sid, tx) for (t, s, sid, tx) in lg if "連結" in tx]
                print(f"    {ename:<22} 届く: " + " / ".join(f"{tx.split('台目')[0]}台目 {s:4.0f} m({sid}){t:5.1f} 秒" for (t, s, sid, tx) in arr[:4]))
                if plan == "CCCC":
                    print(f"    {'':<22} 連結: " + " / ".join(f"{tx.split('台目')[0]}台目 {s:4.0f} m({sid}){t:5.1f} 秒" for (t, s, sid, tx) in lnk[:4])
                          + f" / 3台以上の連結時間 {r['n3']:.1f} 秒")
                else:
                    print(f"    {'':<22} 通り過ぎた回数 {r['passes']}")
        print(f"  射程に入る地点(1970-80年代。列の先頭から {P['RANGE']:.0f} m 以内に入った最初の回の、自車の位置)")
        for name, plan in (("全部連結する", "CCCC"), ("全部見送る", "----")):
            tr, first = [], {}
            simulate(plan, use_nitro=False, trace=tr)
            for (_tk, s_, _v, n_, cs_, _b) in tr:
                for i, (st, cs, _w, _e) in enumerate(cs_):
                    if i not in first and st in ('app', 'wait', 'pass') and 0.0 < cs - (s_ + n_ * P["GAP"]) < P["RANGE"]:
                        first[i] = s_
            print(f"    [{name}] " + " / ".join(f"{i + 1}台目 {first[i]:.0f} m" for i in range(4)))
        print("  1970-80年代で全部見送ったときの出来事(現れ直しを含む)")
        lg = []
        simulate("----", use_nitro=False, log=lg)
        show(lg)

    if on("1"):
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

    if on("2"):
        tsec, _ = section_times()
        print("\n=== 2. スリップストリームだけの価値(連結数を1周固定、ニトロなし) ===")
        for n in (1, 2, 3, 4):
            r = simulate(NONE, n_fixed=n, use_nitro=False)
            print(f"  連結 {n} 台(+{P['SLIP'][n] * 100:.0f}%)を1周: {r['lap']:.2f} 秒 → 得 {L0 - r['lap']:+.2f} 秒(1秒あたり {(L0 - r['lap']) / L0 * 1000:.1f} ミリ秒)")
        t_corner = sum(v for key, v in tsec.items() if O[IDS.index(key)]["kind"] != 'S')
        print(f"  参考: コーナーにいる時間 {t_corner:.1f} 秒(1周の {t_corner / L0 * 100:.0f}%)。ここは横グリップで速度が決まるので、スリップの得が出ない")
        r = simulate("CCCC", use_nitro=False)
        print(f"  規則どおりに4台を連ねた1周(ニトロなし): {r['lap']:.2f} 秒 → 得 {L0 - r['lap']:+.2f} 秒(連結している時間 {r['linked']:.1f} 秒、3台以上 {r['n3']:.1f} 秒)")

    def line(name, r):
        return (f"  {name:<28} 5周 {r['total']:6.2f} 秒  差 {solo['total'] - r['total']:+5.2f}  ニトロ {r['used']:2d} 本  スマッシュ {r['smashes']:2d}  連結 {r['links']:2d} 回"
                f"  切れ {r['breaks']:d} 回  連結の時間 {r['linked']:5.1f} 秒  3台以上の連結時間 {r['n3']:5.1f} 秒  使えなかったエネルギー {r['wasted']:4.1f} 本  方針「{r['policy']}」"
                + (f"  [弾けずに待った {r['failed']:.1f} 秒]" if r["failed"] > 0.05 else "")
                + (f"  [コーナー超過 {r['over']}]" if r["over"] else "") + (f"  [未達 {r['miss88']}]" if r["miss88"] else ""))

    g_s = solo["total"] - best_race("SSSS")["total"]
    if on("3"):
        print("\n=== 3. 5周の合計で比べる(開始時1本。ゲージは持ち越し。差がプラスなら単独より速い) ===")
        print("  単独 = 過去車に関わらず、開始時の1本だけを使う走り。代償は 0% と置く")
        print("  ニトロの使い方は、用意した方針の中でいちばん速かったものを載せる(探した範囲での最良。上限ではない)")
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
        for name, plan, kw in rows:
            r = best_race(plan, **kw)
            res[name.split()[0]] = r
            print(line(name, r))
        bp = best_plan()
        print(line(f"総当たりの最良(作戦 {bp['plan']})", bp))
        bpd = best_plan(release=DROP, after="relink")
        print(line(f"落下で切れる人の最良(作戦 {bpd['plan']})", bpd))
        print("  作戦の文字は、1台目から4台目の扱い(C = 連結 / S = 直線で弾く / X = 射程に入ったらすぐ弾く)。")
        print("  列を保っている間に届いた過去車は列に加わるので、実際に起きた回数は「スマッシュ」「連結」の欄で読む")
        print("  総当たりの上位(36 作戦 × 6 方針のうち、5周が速い順):")
        allr = sorted(((solo["total"] - best_race(pl)["total"], pl) for pl in SEARCH), reverse=True)
        print("    " + " / ".join(f"{pl} {g:+.2f}" for g, pl in allr[:8]))
        print(f"    最良との差が {READ} 秒未満の作戦は {sum(1 for g, _ in allr if allr[0][0] - g < READ)} 通り(優劣として読まない範囲)。最も遅い作戦は {allr[-1][1]} {allr[-1][0]:+.2f}")
        print("  総当たりの全部(作戦ごとに、6 方針のうち5周が最も速いもの。弾・連は、5周で実際に起きたスマッシュと連結の回数)")
        for g, pl in allr:
            r = best_race(pl)
            print(f"    {pl} {g:+.2f}  弾 {r['smashes']:2d}・連 {r['links']:2d}  ニトロ {r['used']:2d} 本  3台以上の連結時間 {r['n3']:5.1f} 秒  使えなかったエネルギー {r['wasted']:.1f} 本  方針「{r['policy']}」")
        print("  方針による幅(同じ作戦で、ニトロの使い方だけを変えたとき):")
        for nm, pl in (("全部弾く", "SSSS"), ("全部連結", "CCCC"), ("1台目だけ弾く", "SCCC")):
            vals = [solo["total"] - race(pl, policy=key)["total"] for key in (ON_CLIMB if pl == "SCCC" else POLICIES)]
            print(f"    {nm}: {min(vals):+.2f} 〜 {max(vals):+.2f}")
        print(f"  → ニトロをいつ使うかで 1 秒前後動く。{READ} 秒より小さい差は、優劣として読まない")

        print("  周ごとのタイム(1周の得 = 過去車がいない・ニトロなしの1周 %.2f 秒との差)" % L0)
        tops = [("単独", NONE, {}), ("全部弾く", "SSSS", {}), ("全部連結", "CCCC", {}), (f"総当たりの最良 {bp['plan']}", bp["plan"], {})]
        best_lap = 0.0
        for nm, pl, kw in tops:
            r = best_race(pl, **kw)
            gains = [L0 - x for x in r["laps"]]
            best_lap = max(best_lap, max(gains))
            print(f"    {nm:<18} " + " ".join(f"{x:.2f}" for x in r["laps"]) + f" / 1周の得 {min(gains):+.2f}〜{max(gains):+.2f}(5周の平均 {sum(gains) / 5:+.2f})")
        one = 0.0
        for pl in ("CCCC", "SCCC", bp["plan"], "SSSS"):
            for pol in POLICIES:
                r = simulate(pl, bars0=3.0, policy=pol, last_lap=True)
                if L0 - r["lap"] > one:
                    one, who = L0 - r["lap"], f"{pl}・方針「{pol}」・{r['used']} 本"
        print(f"    1周だけを見た最大(ゲージ3本で入り、その周で使い切る): {one:+.2f} 秒({who})")
        print(f"    → 比べた範囲での1周の得の最大は 約 {max(one, best_lap):.1f} 秒。5周の平均の最大は {(L0 * 5 - bp['total']) / 5:.2f} 秒")

        print("  わざと未達にした場合(その周はゲージを使い切り、ゲートを 88 mph 未満で通ったことにする。+3.0 秒、ゲージ 0、出口 50 mph)")
        for nm, pl in (("単独", NONE), ("全部弾く", "SSSS"), ("全部連結", "CCCC"), (f"最良 {bp['plan']}", bp["plan"])):
            ok_ = best_race(pl)
            costs = []
            for lapi in range(4):
                bad = best_race(pl, fail=(lapi,))
                costs.append(bad["total"] - ok_["total"])
            print(f"    {nm:<12} 1〜4周目のどれか1回を未達にしたときの損: " + " / ".join(f"{c:+.2f}" for c in costs) + " 秒")
        print("    → どの周でも、未達にすると 3 秒より大きく損をする。比べた範囲では、わざと未達にする得は無い")

        # 例は、上の表に載せた方針(5周がいちばん速かった方針)で、1周目を走らせたもの
        for key, plan, kw in (("C", "CCCC", {}), ("B", "SSSS", {}), ("F2", "SCCC", {}),
                              ("D", "CCCC", dict(release=DROP, after="relink")), ("I", "CCCC", dict(release=DROP, after="cash"))):
            print(f"  1周の出来事の例(作戦 {key}、1周目、ゲージ 1 本から。方針「{res[key]['policy']}」)")
            lg = []; simulate(plan, bars0=1.0, policy=res[key]["policy"], log=lg, **kw); show(lg)
        print(f"  1周の出来事の例(落下で切れる人の最良 {bpd['plan']}、1周目、ゲージ 1 本から。方針「{bpd['policy']}」)")
        lg = []; simulate(bpd["plan"], bars0=1.0, policy=bpd["policy"], release=DROP, after="relink", log=lg); show(lg)

    if on("4"):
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
        print("  注: 「並ぶ代償」は、全部連結と全部弾くの2つの作戦が並ぶ点。混ぜた作戦を含めた最良は、上の表の「総当たりの最良」で読む")

    if on("5"):
        print("\n=== 5. 1台だけを見たときの分かれ目(ほかの3台はいないと仮定。5周の差。秒)===")
        print("  どの列も、連結と弾くに同じミス地点を渡して比べる。連結 = その1台を、消えるまで連ねる。弾く = その1台を直線で弾く(S)か、射程に入ったらすぐ弾く(X)の速いほう")
        print(f"  ○ = 連結のほうが速い / × = 弾くほうが速い / △ = 差が {READ} 秒未満(優劣として読まない)。括弧は、5周で実際に弾けた回数")
        spots = [("クリーン", None), ("すり鉢の入口", S0["I1"] + 5), ("橋の入口", S0["H"] + 5), ("落下の斜め直線の入口", S0["G4"] + 5),
                 ("落下の入口", S0["G1"] + 5), ("頂上", S0["F"] + 5), ("尾根の中ほど", S0["E4"] + 5), ("切り通し", S0["D"] + 5), ("登り直線の入口", S0["C"] + 5)]
        print("  ミス地点: " + " / ".join(f"{n} {m:.0f} m" for n, m in spots if m))
        for k in range(4):
            pl_c = "".join("C" if i == k else "." for i in range(4))
            note = (f"届くのは {P['REACH'][k]:.0f} m" if k == 0
                    else f"ほかに連ねた車が無いので、届くのは {P['REACH'][k]:.0f} m ではなく {reach_point(k, k):.0f} m")
            print(f"  {k + 1}台目({note})")
            for n, m in spots:
                ms = [m if i == k else None for i in range(4)]
                gc = solo["total"] - best_race(pl_c, miss=ms)["total"]
                bs = None
                for ch in "SX":
                    r = best_race("".join(ch if i == k else "." for i in range(4)), miss=ms)
                    if bs is None or r["total"] < bs["total"]:
                        bs = r
                gs = solo["total"] - bs["total"]
                print(f"    {n:<12} 連結 {gc:+5.2f} / 弾く {gs:+5.2f}({bs['smashes']} 回){mark(gc, gs)}")

        print("\n=== 5b. ミスありの過去車が混ざるとき(5周の差。秒。代償 0%)===")
        mixes = [("4台ともクリーン", [None] * 4),
                 ("2台目と4台目が落下の入口でミス", [None, S0["G1"] + 5, None, S0["G1"] + 5]),
                 ("1台目と3台目が落下の入口でミス", [S0["G1"] + 5, None, S0["G1"] + 5, None]),
                 ("4台とも落下の入口でミス", [S0["G1"] + 5] * 4),
                 ("4台とも切り通しでミス", [S0["D"] + 5] * 4),
                 ("4台とも登り直線の入口でミス", [S0["C"] + 5] * 4)]
        for name, ms in mixes:
            rl = best_race("CCCC", miss=ms); rb = best_race("SSSS", miss=ms)
            bm = best_plan(miss=ms)
            print(f"  {name:<22} 全部連結 {solo['total'] - rl['total']:+5.2f}(連結 {rl['links']} 回)/ 全部弾く {solo['total'] - rb['total']:+5.2f}(スマッシュ {rb['smashes']} 回)"
                  f" / 総当たりの最良 {solo['total'] - bm['total']:+5.2f}(作戦 {bm['plan']}。スマッシュ {bm['smashes']} 回・連結 {bm['links']} 回)")

    if on("6"):
        print("\n=== 6. 時代ごと(5周とも同じ時代で走ったと仮定。代償 0%)===")
        for (eid, name, mla, mlo, vm) in T.ERAS:
            e = (mla, mlo, vm)
            s0 = best_race(NONE, era=e); b_ = best_race("SSSS", era=e)
            c0_ = best_race("CCCC", era=e); d0_ = best_race("CCCC", era=e, release=DROP, after="relink")
            i0_ = best_race("CCCC", era=e, release=DROP, after="cash")
            flags = "".join(f" [{nm} 未達 {r['miss88']}]" for nm, r in (("単独", s0), ("弾く", b_), ("連結", c0_), ("落下", d0_), ("落下弾く", i0_)) if r["miss88"])
            flags += "".join(f" [{nm} コーナー超過 {r['over']}]" for nm, r in (("単独", s0), ("弾く", b_), ("連結", c0_), ("落下", d0_), ("落下弾く", i0_)) if r["over"])
            print(f"  {name:<22} 単独 {s0['total']:6.2f} 秒 / 全部弾く {s0['total'] - b_['total']:+5.2f} / 全部連結(最後まで) {s0['total'] - c0_['total']:+5.2f} / 全部連結(落下で切れ橋から) {s0['total'] - d0_['total']:+5.2f}"
                  f" / 全部連結(落下で切れたら弾く) {s0['total'] - i0_['total']:+5.2f}{flags}")

    if on("7"):
        print("\n=== 7. 干渉の点(LIVE)。順位には使わず、称号と解放に使う ===")
        print("  連結の点は、その周に進んだ距離の最大が伸びた分に比例して足す(1 m あたり 1台 0.4 / 2台 1.0 / 3台 2.4 / 4台 3.2 点)。端数は周の終わりに1回だけ切り捨てる")
        r1 = simulate("CCCC", use_nitro=False)
        full = live_points(r1["dist"])
        print(f"  全部連結を最後まで(1周): 連結 {full} + ワープ 1000 + 3台以上でワープ 1000 = {full + 2000} 点(連結したまま進んだ距離 " + " / ".join(f"{n}台 {r1['dist'][n]:.0f} m" for n in (1, 2, 3, 4)) + ")")
        print(f"  1周の天井(ゲートを出た瞬間から4台連結と仮定): {int(LIVE_PT[4] * TOTAL)} + 2000 = {int(LIVE_PT[4] * TOTAL) + 2000} 点")
        print(f"  全部スマッシュ(1周): 300 × 4 = 1200、4台すべて弾くと ×1.5 で 1800 + ワープ 1000 = {1800 + 1000} 点")

    if on("8"):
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
        keep_d, keep_p, keep_s, keep_g = P["DRAIN"], P["PREMIUM"], dict(P["SLIP"]), P["GAP"]
        knob("今の値")
        for prem in (1.10, 1.25, 1.50):
            P["PREMIUM"] = prem
            knob(f"弾く倍率 {prem:.2f}")
        P["PREMIUM"] = keep_p
        for mul in (0.5, 1.5, 2.0):
            P["SLIP"] = {key: v * mul for key, v in keep_s.items()}
            knob(f"スリップを {mul:.1f} 倍")
        P["SLIP"] = keep_s
        for drain in (20.0, 40.0):
            P["DRAIN"] = drain
            knob(f"渡す秒数 {drain:.0f}")
        P["DRAIN"] = keep_d
        for gp in (10.0, 13.0, 15.0, 18.0):
            P["GAP"] = gp
            knob(f"車間 {gp:.0f} m")
        P["GAP"] = keep_g
