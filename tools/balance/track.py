# -*- coding: utf-8 -*-
"""PARADOX RALLY 88: コース骨格の検算。
- 区間表(直線と円弧)を積分して、1周が閉じるか、立体交差がどこにできるかを確かめる
- 1 m 刻みの速度プロファイル(後退パスでブレーキ、前進パスで加速)で、時代ごとの理想ラップを出す
- 最終直線でゲートを通る速度を、すり鉢の出口速度・連結数・ニトロを焚く位置で出す
実行: python track.py [出力json]
数値はすべて仮。実機の手触りではなく、寸法のつじつまを確かめるための計算。

理想走行の条件: コースの中心線を走る。ドリフト、壁走行、ニトロ、連結は使わない。
走行モデルの式(docs/features/driving/design.md の「走行モデルの式」と同じ):
  加速       a = a0 × 加速の倍率 × (1 − (v / 最高速)²)。上限は 0.75 × 縦グリップ × g × 加速の倍率
  最高速超過  a = −30 × (v / 最高速 − 1)
  勾配       a から g × 勾配 を引く(登りで遅く、下りで速くなる)
  ブレーキ    縦グリップ × g + 1.0 + g × 勾配
  コーナー    限界速度 = √((横グリップ × g × 1.15 + g × tan(バンク角)) × 半径)
"""
import math, json, sys

G = 9.81
MPH = 0.44704
JUDGE_MPH = 88.0            # ワープの判定。表示の「88」と同じ値で、検算もこの値で行う
V88 = JUDGE_MPH * MPH       # 39.34 m/s
NITRO_T, NITRO_V, NITRO_A = 1.78, 1.20, 1.50    # ニトロ1本: 秒、最高速の倍率、加速の倍率
DRAG_OVER = 30.0            # 最高速を超えているときの減速の係数

# ---------------------------------------------------------------- 区間表
# 種類: 'S'=直線(長さ m)  'L'=左円弧(角度 deg)  'R'=右円弧(角度 deg)
# X(落下の斜め直線)と Y(アーチ橋の直線)は、1周が閉じる条件から解く
# 値はすべて V に置く(試算で差し替えやすくするため)。直線は長さ m、円弧は (角度 deg, 半径 m)
# A(出口直線)と J(最終直線)は同じ直線の上にあり、合計 380 m。ゲートはその途中にある。
# A と J の配分を変えても、1周の形と長さは変わらない(ゲートの位置だけが動く)
V = {
    "A": 200, "B": (100, 52), "C": 150, "D": (95, 24),
    "E1": 25, "E2": (35, 85), "E3": 20, "E4": (45, 75), "E5": 20, "E6": (25, 95), "F": 30,
    "G1": (90, 34), "G2": 20, "G3": (55, 32), "G5": (55, 36),
    "I1": 28, "I2": 38, "I3": 54, "J": 180,
}
# 高低差 m(合計 0 で1周が閉じる)
DZ = {
    "A": -1.5, "B": +1.0, "C": +18.5, "D": +3.5,
    "E1": +1.0, "E2": +1.5, "E3": +1.0, "E4": +1.5, "E5": +0.5, "E6": +0.5, "F": 0.0,
    "G1": -5.0, "G2": -2.0, "G3": -3.0, "G4": -5.0, "G5": -3.0, "H": -1.5,
    "I1": -2.5, "I2": -2.5, "I3": -2.0, "J": -1.0,
}
PARAM = V
FINISH = ("I1", "I2", "I3", "J", "A")   # 滑走路(すり鉢・最終直線・出口直線)。どの時代も硬い路面
FINISH_FLOOR = 0.70                # 滑走路のグリップ下限
DRIFT_IDS = ("D", "G1", "G3", "G5", "I1")   # ドリフトで出口が速くなるコーナー(半径 36 m 以下)

def sections(X, Y, P=None):
    P = P or V
    rows = [  # (id, 名前, 種類, 値, 幅 m, バンク deg)
        ("A",  "出口直線",      'S', P["A"],  13, 0),
        ("B",  "第1コーナー",   'L', P["B"],  13, 0),
        ("C",  "登り直線",      'S', P["C"],  11, 0),
        ("D",  "切り通し",      'L', P["D"],   8, 0),
        ("E1", "尾根 直線",     'S', P["E1"],  8, 0),
        ("E2", "尾根 右",       'R', P["E2"],  8, 0),
        ("E3", "尾根 直線",     'S', P["E3"],  8, 0),
        ("E4", "尾根 左",       'L', P["E4"],  8, 0),
        ("E5", "尾根 直線",     'S', P["E5"],  8, 0),
        ("E6", "尾根 右",       'R', P["E6"],  8, 0),
        ("F",  "頂上クレスト",  'S', P["F"],   9, 0),
        ("G1", "落下 左",       'L', P["G1"],  9, 0),
        ("G2", "落下 直線",     'S', P["G2"],  9, 0),
        ("G3", "落下 右",       'R', P["G3"],  9, 0),
        ("G4", "落下 斜め直線", 'S', X,        9, 0),
        ("G5", "落下 左",       'L', P["G5"],  9, 0),
        ("H",  "アーチ橋の直線", 'S', Y,       10, 0),
        ("I1", "すり鉢 入口",   'R', (90, P["I1"]), 11, 12),
        ("I2", "すり鉢 中",     'R', (90, P["I2"]), 11, 12),
        ("I3", "すり鉢 出口",   'R', (90, P["I3"]), 11, 12),
        ("J",  "最終直線",      'S', P["J"],  13, 0),
    ]
    out = []
    for (sid, name, kind, val, w, bank) in rows:
        if kind == 'S':
            out.append((sid, name, kind, val, 0, DZ[sid], w, bank))
        else:
            out.append((sid, name, kind, val[0], val[1], DZ[sid], w, bank))
    return out

def integrate(secs):
    """各区間の始点・終点・向きを返す。向きは東=0度、反時計回りが正。"""
    x = y = h = z = 0.0
    out = []
    for (sid, name, kind, val, R, dz, w, bank) in secs:
        x0, y0, h0, z0 = x, y, h, z
        if kind == 'S':
            L = val
            x += L * math.cos(math.radians(h))
            y += L * math.sin(math.radians(h))
        else:
            L = R * math.radians(val)
            sgn = 1 if kind == 'L' else -1
            cx = x + R * math.cos(math.radians(h + 90 * sgn))
            cy = y + R * math.sin(math.radians(h + 90 * sgn))
            h += sgn * val
            x = cx + R * math.cos(math.radians(h - 90 * sgn))
            y = cy + R * math.sin(math.radians(h - 90 * sgn))
        z += dz
        out.append(dict(id=sid, name=name, kind=kind, L=L, R=R, ang=(val if kind != 'S' else 0),
                        dz=dz, w=w, bank=bank, p0=(x0, y0), p1=(x, y), h0=h0, h1=h, z0=z0, z1=z))
    return out

def solve_xy(P=None):
    """閉合条件(x, y が 0 に戻る)から X, Y を解く。終点は X, Y に対して線形。"""
    def end(X, Y):
        return integrate(sections(X, Y, P))[-1]["p1"]
    e00, e10, e01 = end(0, 0), end(1, 0), end(0, 1)
    a11, a21 = e10[0] - e00[0], e10[1] - e00[1]
    a12, a22 = e01[0] - e00[0], e01[1] - e00[1]
    det = a11 * a22 - a12 * a21
    X = (-e00[0] * a22 + e00[1] * a12) / det
    Y = (-a11 * e00[1] + a21 * e00[0]) / det
    return X, Y

def polyline(o, ds=1.0):
    """約 1 m 刻みの中心線。"""
    pts, s = [], 0.0
    for i, c in enumerate(o):
        n = max(1, int(round(c["L"] / ds)))
        for k in range(n):
            t = (k + 0.5) / n
            if c["kind"] == 'S':
                x = c["p0"][0] + (c["p1"][0] - c["p0"][0]) * t
                y = c["p0"][1] + (c["p1"][1] - c["p0"][1]) * t
                R = 0.0
            else:
                sgn = 1 if c["kind"] == 'L' else -1
                h = c["h0"] + (c["h1"] - c["h0"]) * t
                cx = c["p0"][0] + c["R"] * math.cos(math.radians(c["h0"] + 90 * sgn))
                cy = c["p0"][1] + c["R"] * math.sin(math.radians(c["h0"] + 90 * sgn))
                x = cx + c["R"] * math.cos(math.radians(h - 90 * sgn))
                y = cy + c["R"] * math.sin(math.radians(h - 90 * sgn))
                R = sgn * c["R"]
            pts.append(dict(s=s + c["L"] * t, x=x, y=y, z=c["z0"] + c["dz"] * t, R=R, i=i, id=c["id"],
                            ds=c["L"] / n, grade=c["dz"] / c["L"], bank=c["bank"]))
        s += c["L"]
    return pts, s

def crossing(pts, total):
    """自己交差(立体交差)。コース上で 60 m 以上離れた点どうしが最も近づく所。"""
    best = None
    for a in range(0, len(pts), 2):
        for b in range(a + 60, len(pts), 2):
            if total - (pts[b]["s"] - pts[a]["s"]) < 60:
                continue
            d = math.hypot(pts[a]["x"] - pts[b]["x"], pts[a]["y"] - pts[b]["y"])
            if d < 3.0 and (best is None or d < best[0]):
                best = (d, a, b)
    return best

def build():
    X, Y = solve_xy()
    o = integrate(sections(X, Y))
    pts, total = polyline(o)
    return X, Y, o, pts, total

# ---------------------------------------------------------------- 車と時代
CAR = dict(a0=7.5, vtop=100 * MPH)     # 加速 a = a0 * (1 - (v/vtop)^2)。vtop 44.70 m/s = 100 mph
K_LAT, K_TRAC, K_BRAKE = 1.15, 0.75, 1.00
ERAS = [  # (id, 名前, 横グリップ, 縦グリップ, 最高速の倍率)
    ("ancient",   "古代(クロカン)",          0.60, 0.45, 1.00),
    ("medieval",  "中世(グラベル)",          0.66, 0.55, 1.00),
    ("earlymod",  "近世(石畳)",              0.72, 0.65, 1.00),
    ("y1980",     "1970-80年代(濡れた舗装)", 0.80, 0.80, 1.00),
    ("modern",    "現代(乾いた峠)",          1.00, 1.00, 1.00),
    ("nearfut",   "近未来(濡れた高架)",      0.90, 0.90, 1.00),
    ("farfut",    "超未来(磁力と光)",        1.20, 1.20, 1.00),   # 最高速は上げない
]

def grips(pts, mu_lat, mu_long, finish=None):
    """地点ごとの横グリップと縦グリップ。滑走路は、時代の値と下限 0.70 の大きいほう。
    finish = (横, 縦) を渡すと、滑走路ではその値をそのまま使う(車ごとの差を滑走路に入れないとき用。cars.py)。"""
    la, lo = [], []
    for p in pts:
        f = p["id"] in FINISH
        if f and finish is not None:
            la.append(finish[0]); lo.append(finish[1])
            continue
        la.append(max(mu_lat, FINISH_FLOOR) if f else mu_lat)
        lo.append(max(mu_long, FINISH_FLOOR) if f else mu_long)
    return la, lo

def accel(v, vt, am, mu_long, grade):
    """車の加速 m/s2。vt = そのときの最高速、am = 加速の倍率。"""
    a = CAR["a0"] * am * (1 - (v / vt) ** 2) if v < vt else -DRAG_OVER * (v / vt - 1)
    return min(a, mu_long * G * K_TRAC * am) - G * grade

def envelope(pts, la, lo, cm=1.0, static_mul=None, brake_mul=1.0):
    """コーナーの限界速度 vlim と、ブレーキで間に合う上限速度 env。
    cm = コーナーの限界速度にかける倍率(1未満で、遅いラインを表す)。ブレーキの逆算にも同じ倍率を入れる。
    static_mul(p) = 区間ごとの倍率(ドリフト、壁走行、補助)。brake_mul = ブレーキの強さの倍率(補助の検算用)。
    ゲートはトンネルで区切られるので、周の継ぎ目はつながない。"""
    n = len(pts)
    vlim = []
    for k, p in enumerate(pts):
        if p["R"] == 0:
            vlim.append(99.0)
        else:
            alat = la[k] * G * K_LAT + G * math.tan(math.radians(p["bank"]))
            vlim.append(math.sqrt(alat * abs(p["R"])) * cm * (static_mul(p) if static_mul else 1.0))
    env = vlim[:]
    for k in range(n - 1, -1, -1):
        nxt = env[k + 1] if k + 1 < n else 99.0
        b = (lo[k] * G * K_BRAKE + 1.0) * brake_mul + G * pts[k]["grade"]
        env[k] = min(env[k], math.sqrt(nxt * nxt + 2 * max(b, 0.5) * pts[k]["ds"]))
    return vlim, env

def lap_profile(pts, mu_lat, mu_long, vtop_mul=1.0, boost=None, v_start=None, corner_mul=None,
                static_mul=None, brake_mul=1.0, info=None, finish=None):
    """速度プロファイル。
    boost(p, t, v) -> (最高速の倍率, 加速の倍率): スリップストリームやニトロ。
    corner_mul(p, t) -> コーナー限界速度の倍率(1未満で遅いラインを表す)。その時点の倍率でブレーキの逆算もやり直す。
    v_start を与えると、その速度で s=0(ゲート出口)を出る。
    info に辞書を渡すと、over(倍率が変わった直後に、ブレーキが間に合わずコーナーの限界を超えた回数)を入れる。
    finish = (横, 縦) を渡すと、滑走路ではその値を使う(grips を参照)。"""
    n = len(pts)
    la, lo = grips(pts, mu_lat, mu_long, finish)
    envs = {1.0: envelope(pts, la, lo, 1.0, static_mul, brake_mul)}
    v = min(v_start if v_start else V88, 99.0)
    t = 0.0
    prof = []
    over = 0
    for k in range(n):
        p = pts[k]
        vm, am = boost(p, t, v) if boost else (1.0, 1.0)
        cm = corner_mul(p, t) if corner_mul else 1.0
        if cm not in envs:
            envs[cm] = envelope(pts, la, lo, cm, static_mul, brake_mul)
        vlim, env = envs[cm]
        a = accel(v, CAR["vtop"] * vtop_mul * vm, am, lo[k], p["grade"])
        vn = math.sqrt(max(v * v + 2 * a * p["ds"], 1.0))
        if k + 1 < n and vn > env[k + 1]:
            b = lo[k] * G * K_BRAKE + 1.0 + G * p["grade"]       # 踏めるブレーキは全力ぶん
            vn = max(env[k + 1], math.sqrt(max(v * v - 2 * max(b, 0.5) * p["ds"], 1.0)))
            if vn > vlim[k + 1] + 0.01:
                over += 1
        prof.append(dict(s=p["s"], v=v, t=t, i=p["i"], id=p["id"], env=envs[1.0][1][k]))
        t += p["ds"] / ((v + vn) / 2)
        v = vn
    if info is not None:
        info["over"] = over
    return prof, t, v

def steady_lap(pts, mu_lat, mu_long, vtop_mul=1.0, **kw):
    """ゲート出口を 88 mph で出る1周(ワープ成功時の出口速度は 88 mph に固定)。"""
    return lap_profile(pts, mu_lat, mu_long, vtop_mul, v_start=V88, **kw)

def free_run_A(pts, mu_lat, mu_long):
    """出口直線で、ブレーキを踏まずに走れる距離(第1コーナーに間に合う限界まで)と、踏み始める時刻。"""
    prof, _, _ = lap_profile(pts, mu_lat, mu_long, v_start=V88)
    for q, q2 in zip(prof, prof[1:]):
        if q["id"] != "A":
            break
        if q2["v"] < q["v"] - 1e-9:
            return q["s"], q["t"]
    return float(V["A"]), None

# ---------------------------------------------------------------- 最終直線とゲート
def final_straight(v0, mu_long, slip=0.0, nitro_at=None, bars=1, L=None, vtop_mul=1.0, a_mul=1.0):
    """最終直線を v0(m/s)から走り、ゲートを通る。
    nitro_at = ニトロを焚く位置(最終直線の入口からの m)。None なら使わない。bars 本を続けて使う。
    slip = 連結によるスリップ(最高速と加速の上乗せ)。倍率は足さずに掛ける: (1 + slip) × ニトロの倍率。
    戻り値: (ゲートを通る速度 m/s, 88 mph に届いた位置 m または None, 通過の秒)"""
    L = float(V["J"]) if L is None else L
    grade = DZ["J"] / V["J"]
    mu = max(mu_long, FINISH_FLOOR)
    v, x, t, dt = max(v0, 0.5), 0.0, 0.0, 1 / 480
    nit, left, x88 = 0.0, bars, None
    while x < L:
        if nitro_at is not None and left > 0 and nit <= 0 and x >= nitro_at:
            nit = NITRO_T
            left -= 1
        vm = (1 + slip) * (NITRO_V if nit > 0 else 1.0)
        am = (1 + slip) * (NITRO_A if nit > 0 else 1.0) * a_mul
        v += accel(v, CAR["vtop"] * vtop_mul * vm, am, mu, grade) * dt
        x += v * dt
        t += dt
        nit -= dt
        if x88 is None and v >= V88:
            x88 = x
    return v, x88, t

def best_nitro(v0, mu_long, slip=0.0, bars=1, L=None, step=2.0):
    """ニトロを焚く位置を走査して、ゲートの速度が最も高くなる位置を探す。戻り値: (速度 m/s, 位置 m)"""
    L = float(V["J"]) if L is None else L
    best = (-1.0, None)
    k = 0.0
    while k <= L:
        g = final_straight(v0, mu_long, slip, nitro_at=k, bars=bars, L=L)[0]
        if g > best[0]:
            best = (g, k)
        k += step
    return best

def nitro_window(v0, mu_long, slip=0.0, L=None, step=1.0):
    """88 に届く、ニトロを焚く位置の範囲(最終直線の入口からの m)。届く位置が無ければ None。"""
    L = float(V["J"]) if L is None else L
    ok = []
    k = 0.0
    while k <= L:
        if final_straight(v0, mu_long, slip, nitro_at=k, L=L)[0] >= V88:
            ok.append(k)
        k += step
    return (min(ok), max(ok)) if ok else None

def gate_threshold(mu_long, slip=0.0, nitro=None, L=None, vtop_mul=1.0, a_mul=1.0):
    """88 mph に届く、最終直線の入口の最低速度(mph)。止まっていても届くなら 0。
    nitro: None=使わない / 'now'=入口ですぐ焚く / 'best'=いちばん効く位置で焚く"""
    def ok(v_mph):
        v0 = v_mph * MPH
        if nitro == 'best':
            return best_nitro(v0, mu_long, slip, L=L)[0] >= V88
        at = 0.0 if nitro == 'now' else None
        return final_straight(v0, mu_long, slip, nitro_at=at, L=L, vtop_mul=vtop_mul, a_mul=a_mul)[0] >= V88
    if ok(0.0):
        return 0.0
    lo_, hi_ = 0.0, 80.0
    for _ in range(26):
        mid = (lo_ + hi_) / 2
        if ok(mid):
            hi_ = mid
        else:
            lo_ = mid
    return hi_

if __name__ == "__main__":
    X, Y, o, pts, total = build()
    P = PARAM
    print("=== 1. 閉合と立体交差 ===")
    print(f"閉合から解いた直線: G4(落下の斜め) X = {X:.1f} m / H(アーチ橋) Y = {Y:.1f} m")
    print(f"終点の誤差 ({o[-1]['p1'][0]:.3f}, {o[-1]['p1'][1]:.3f}) m / 向き {o[-1]['h1']:.1f} 度 / 高さ {o[-1]['z1']:+.2f} m")
    left = sum(c["ang"] for c in o if c["kind"] == 'L'); right = sum(c["ang"] for c in o if c["kind"] == 'R')
    nl = sum(1 for c in o if c["kind"] == 'L'); nr = sum(1 for c in o if c["kind"] == 'R')
    print(f"左 {nl} 区間 合計 {left} 度 / 右 {nr} 区間 合計 {right} 度 / 差 {left - right} 度(0 なら8の字)")
    print(f"1周の長さ {total:.0f} m / 直線の合計 {sum(c['L'] for c in o if c['kind'] == 'S'):.0f} m")
    print(f"ゲートのある直線: 最終直線 {P['J']} m + 出口直線 {P['A']} m = {P['J'] + P['A']} m。ゲートはすり鉢の出口から {P['J']} m")
    cr = crossing(pts, total)
    if cr:
        d, a, b = cr
        print(f"立体交差: 区間 {pts[a]['id']} の s={pts[a]['s']:.0f} m(高さ {pts[a]['z']:+.1f} m)が、"
              f"区間 {pts[b]['id']} の s={pts[b]['s']:.0f} m(高さ {pts[b]['z']:+.1f} m)の上を通る。高さの差 {abs(pts[a]['z'] - pts[b]['z']):.1f} m")
        jstart = next(p["s"] for p in pts if p["id"] == "J")
        print(f"  交差は最終直線の入口から {pts[b]['s'] - jstart:.0f} m 先")
    zs = [p["z"] for p in pts]; xs = [p["x"] for p in pts]; ys = [p["y"] for p in pts]
    print(f"最高点 {max(zs):+.1f} m / 最低点 {min(zs):+.1f} m / 高低差 {max(zs) - min(zs):.1f} m / "
          f"最急勾配 {max(abs(c['dz'] / c['L']) for c in o) * 100:.1f} %")
    print(f"敷地 東西 {max(xs) - min(xs):.0f} m × 南北 {max(ys) - min(ys):.0f} m")

    print("\n=== 2. 区間表(1970-80年代、理想走行) ===")
    prof, T, vend = steady_lap(pts, 0.80, 0.80)
    print("id  名前          種類 長さm 半径m 角度 高低m 勾配%  幅m  入口 最低 最高 出口(mph) 通過秒 累計秒  始点m")
    rows = []
    for i, c in enumerate(o):
        ps = [q for q in prof if q["i"] == i]
        k1 = prof.index(ps[-1]) + 1
        t1 = prof[k1]["t"] if k1 < len(prof) else T
        vout = (prof[k1]["v"] if k1 < len(prof) else vend) / MPH
        vin = ps[0]["v"] / MPH
        vmin = min(min(q["v"] for q in ps) / MPH, vout); vmax = max(max(q["v"] for q in ps) / MPH, vout)
        rows.append(dict(id=c["id"], name=c["name"], kind=c["kind"], L=c["L"], R=c["R"], ang=c["ang"], dz=c["dz"],
                         grade=100 * c["dz"] / c["L"], w=c["w"], bank=c["bank"], vin=vin, vmin=vmin, vmax=vmax, vout=vout,
                         dt=t1 - ps[0]["t"], t1=t1, s0=ps[0]["s"] - c["L"] / len(ps) / 2))
        r = rows[-1]
        print(f"{r['id']:<3} {r['name']:<10} {r['kind']} {r['L']:6.1f} {r['R']:5.0f} {r['ang']:4.0f} {r['dz']:+6.1f} {r['grade']:+6.1f} {r['w']:4.0f}"
              f"  {vin:4.0f} {vmin:4.0f} {vmax:4.0f} {vout:4.0f}      {r['dt']:5.2f} {r['t1']:6.2f}  {r['s0']:6.1f}")
    print(f"理想ラップ {T:.2f} 秒({T / 1.7778:.1f} 小節)/ 目安タイム(理想×1.05) {T * 1.05:.2f} 秒 / 平均 {total / T / MPH:.1f} mph({total / T:.1f} m/s)")

    print("\n=== 3. 時代ごとのラップ ===")
    era_rows = []
    for (eid, name, mla, mlo, vm) in ERAS:
        pr, T1, ve = steady_lap(pts, mla, mlo, vm)
        vI = [q for q in pr if q["id"] == "J"][0]["v"]                     # 最終直線の入口の速度
        vg, x88, _ = final_straight(vI, mlo, vtop_mul=vm)
        vd = min(q["v"] for q in pr if q["id"] == "D") / MPH
        vmaxA = max(q["v"] for q in pr if q["id"] == "A") / MPH
        fr, tb = free_run_A(pts, mla, mlo)
        era_rows.append(dict(id=eid, name=name, mu_lat=mla, mu_long=mlo, ideal=T1, par=T1 * 1.05, gate=vg / MPH,
                             bowl_exit=vI / MPH, x88=x88, pct88=x88 / P["J"] * 100, v_cut=vd, free_run=fr, brake_t=tb, vmax_A=vmaxA))
        print(f"{name:<22} 横{mla:.2f} 縦{mlo:.2f}  理想 {T1:5.2f}  目安 {T1 * 1.05:5.2f} 秒  切り通し {vd:4.1f} mph  "
              f"すり鉢出口 {vI / MPH:4.1f} mph  88到達 {x88:3.0f} m(最終直線の {x88 / P['J'] * 100:4.1f}%)  ゲート {vg / MPH:5.1f} mph  "
              f"出口直線: 最高 {vmaxA:4.1f} mph、ブレーキまで {fr:3.0f} m({tb:.1f} 秒)")
    print(f"7時代の目安タイムの平均 {sum(r['par'] for r in era_rows) / 7:.2f} 秒 / 最短 {min(r['par'] for r in era_rows):.2f} / 最長 {max(r['par'] for r in era_rows):.2f}")

    print(f"\n=== 4. 最終直線 {P['J']} m とゲート(判定 {JUDGE_MPH:.1f} mph 以上。1970-80年代)===")
    v_clean = era_rows[3]["bowl_exit"]
    cases = [("きれいに出る", v_clean)] + [(f"こすり{n}回(×0.85^{n})", v_clean * 0.85 ** n) for n in (1, 2, 3, 4)] + \
            [("入口を 30 mph で通る", 30.0), ("入口で止まる", 0.0)]
    cols = [("単独", 0.0, None), ("連結1", 0.02, None), ("連結2", 0.04, None), ("連結3", 0.08, None), ("連結4", 0.10, None)]
    print("ゲートを通る速度 mph(○=88 以上)。補助なし。ニトロは1本。「すぐ」=入口で焚く、「最適」=ゲートの速度が最も高くなる位置で焚く")
    print("連結の列は「その台数を連ねたまま入口を通った」と仮に置いた値。クラッシュ・落下・復帰の直後は列が切れているので、事故のあとに当てはまるのは単独とニトロの列だけ")
    print(f"{'すり鉢の出方':<18} 出口mph  " + "  ".join(f"{c[0]:<8}" for c in cols) + "  ニトロすぐ  ニトロ最適(焚く位置)  単独で88に届く位置")
    gate_rows = []
    for name, vm_ in cases:
        v0 = vm_ * MPH
        cells = []
        for cname, slip, _ in cols:
            g = final_straight(v0, 0.80, slip)[0] / MPH
            cells.append(g)
        gn = final_straight(v0, 0.80, nitro_at=0.0)[0] / MPH
        gb, kb = best_nitro(v0, 0.80)
        x88 = final_straight(v0, 0.80)[1]
        gate_rows.append(dict(name=name, v0=vm_, cells=cells, nitro_now=gn, nitro_best=gb / MPH, nitro_at=kb, x88=x88))
        print(f"{name:<18} {vm_:5.1f}   " + "  ".join(f"{g:5.1f}{'○' if g >= JUDGE_MPH else '×'}  " for g in cells) +
              f"  {gn:5.1f}{'○' if gn >= JUDGE_MPH else '×'}     {gb / MPH:5.1f}{'○' if gb >= V88 else '×'}({kb:3.0f} m)        " +
              (f"{x88:3.0f} m" if x88 else "届かない"))
    print("\n88 に届く、最終直線の入口の最低速度 mph(0 = 止まっていても届く)")
    thr_rows = []
    for (eid, name, mla, mlo, vm) in ERAS:
        th = [gate_threshold(mlo, s) for s in (0.0, 0.02, 0.04, 0.08, 0.10)]
        tn, tb = gate_threshold(mlo, nitro='now'), gate_threshold(mlo, nitro='best')
        thr_rows.append(dict(id=eid, solo=th[0], link=th[1:], nitro_now=tn, nitro_best=tb))
        print(f"  {name:<22} 単独 {th[0]:4.1f} / 連結1 {th[1]:4.1f} / 連結2 {th[2]:4.1f} / 連結3 {th[3]:4.1f} / 連結4 {th[4]:4.1f} / ニトロすぐ {tn:4.1f} / ニトロ最適 {tb:4.1f}")
    print("\nすり鉢を何回こすっても届くか(時代ごと。単独、補助なし、ニトロなし。こすり1回で速度 ×0.85)")
    scrape_rows = []
    for er, th in zip(era_rows, thr_rows):
        (eid, name, mla, mlo, vm) = next(e for e in ERAS if e[0] == er["id"])
        gs = [final_straight(er["bowl_exit"] * 0.85 ** n * MPH, mlo, vtop_mul=vm)[0] / MPH for n in range(0, 7)]
        n_ok = max(n for n in range(0, 7) if gs[n] >= JUDGE_MPH)
        assert n_ok < 6                                  # 数えた回数の中に、届かなくなる回がある
        scrape_rows.append(dict(id=eid, bowl_exit=er["bowl_exit"], solo=th["solo"], gates=gs, n_ok=n_ok))
        print(f"  {name:<22} すり鉢の出口 {er['bowl_exit']:4.1f} mph / 単独で届く入口の最低速度 {th['solo']:4.1f} mph / "
              + " / ".join(f"{n}回 {er['bowl_exit'] * 0.85 ** n:4.1f} → {gs[n]:4.1f}{'○' if gs[n] >= JUDGE_MPH else '×'}" for n in range(0, 6)) + f" / 届くのは {n_ok} 回まで")
    print("\nM0 の合否に使う条件(補助なし、過去車なし。入口の速度と、ニトロを焚く位置を決めて走る)")
    m0_rows = []
    for (eid, name, mla, mlo, vm) in ERAS:
        if eid not in ("y1980", "ancient"):
            continue
        g40 = final_straight(40 * MPH, mlo)[0] / MPH
        g30 = final_straight(30 * MPH, mlo)[0] / MPH
        g30n = final_straight(30 * MPH, mlo, nitro_at=110.0)[0] / MPH
        m0_rows.append(dict(id=eid, v40=g40, v30=g30, v30_nitro110=g30n))
        print(f"  {name:<22} 入口 40 mph・ニトロなし {g40:5.2f}{'○' if g40 >= JUDGE_MPH else '×'} / 入口 30 mph・ニトロなし {g30:5.2f}{'○' if g30 >= JUDGE_MPH else '×'}"
              f" / 入口 30 mph・入口から 110 m でニトロ1本 {g30n:5.2f}{'○' if g30n >= JUDGE_MPH else '×'}")
    print("\nニトロを焚いて 88 に届く位置の範囲(最終直線の入口からの m。1970-80年代、単独)")
    for name, vm_ in (("こすり3回", v_clean * 0.85 ** 3), ("入口を 30 mph で通る", 30.0), ("入口で止まる", 0.0)):
        w = nitro_window(vm_ * MPH, 0.80)
        print(f"  {name:<22} " + (f"{w[0]:.0f}〜{w[1]:.0f} m(ゲートの {P['J'] - w[1]:.0f}〜{P['J'] - w[0]:.0f} m 手前)" if w else "どこで焚いても届かない"))
    print("  入口を 30 mph で通り、焚く位置を変えたとき: "
          + " / ".join(f"{at} m {final_straight(30 * MPH, 0.80, nitro_at=float(at))[0] / MPH:.2f}" for at in (0, 110, 170, 177, 178, 179, 180)) + " mph")
    print("\n最終直線の途中から 30 mph で走り直したとき(クラッシュや復帰のあと。補助なし)。ゲートを通る速度 mph")
    print("  ゲートまで   単独    ニトロ1本  2本    3本")
    restart_rows = []
    for d in (180, 150, 120, 100, 90, 80, 70, 60, 50):
        g0 = final_straight(30 * MPH, 0.80, L=d)[0] / MPH
        gs = [best_nitro(30 * MPH, 0.80, bars=b, L=d, step=1.0)[0] / MPH for b in (1, 2, 3)]
        restart_rows.append(dict(d=d, solo=g0, bars=gs))
        print(f"  {d:4d} m     {g0:5.1f}{'○' if g0 >= JUDGE_MPH else '×'}  " + "  ".join(f"{g:5.1f}{'○' if g >= JUDGE_MPH else '×'}" for g in gs))
    print("\n初回の88アシスト(最初のレースの最初のゲートだけ)。88 に届く入口の最低速度 mph")
    for name, vmul, amul in (("加速だけ +10%", 1.00, 1.10), ("最高速と加速を +10%", 1.10, 1.10)):
        print(f"  {name:<18} {gate_threshold(0.80, vtop_mul=vmul, a_mul=amul):4.1f}(古代 {gate_threshold(0.45, vtop_mul=vmul, a_mul=amul):4.1f})")
    a0 = final_straight(30 * MPH, 0.80, L=80.0, vtop_mul=1.10, a_mul=1.10)[0] / MPH
    ab = [max(final_straight(30 * MPH, 0.80, nitro_at=float(k), bars=b, L=80.0, vtop_mul=1.10, a_mul=1.10)[0] for k in range(0, 81)) / MPH for b in (1, 2, 3)]
    print(f"  アシスト中に、ゲートまで 80 m から 30 mph で走り直したとき(いちばん効く位置で焚く): ニトロなし {a0:.1f}{'○' if a0 >= JUDGE_MPH else '×'} / "
          + " / ".join(f"{b}本 {g:.1f}{'○' if g >= JUDGE_MPH else '×'}" for b, g in zip((1, 2, 3), ab)))

    json.dump(dict(X=X, Y=Y, total=total, rows=rows, eras=era_rows, ideal80=T, gate=gate_rows, thresholds=thr_rows, restart=restart_rows,
                   scrapes=scrape_rows, m0=m0_rows),
              open(sys.argv[1] if len(sys.argv) > 1 else "track_out.json", "w", encoding="utf-8"), ensure_ascii=False, indent=1)
