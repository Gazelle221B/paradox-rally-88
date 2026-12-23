# -*- coding: utf-8 -*-
"""PARADOX RALLY 88: コース骨格の検算。
- 区間表(直線と円弧)を積分して、1周が閉じるか、立体交差がどこにできるかを確かめる
- 1 m 刻みの速度プロファイル(後退パスでブレーキ、前進パスで加速)で、時代ごとの基準ラップを出す
- 最終直線で 88 mph に届く距離を、すり鉢の出口速度・連結数・ニトロの有無で出す
実行: py track.py [出力json]
数値はすべて仮。実機の手触りではなく、寸法のつじつまを確かめるための計算。
"""
import math, json, sys

G = 9.81
MPH = 0.44704
V88 = 88 * MPH  # 39.34 m/s

# ---------------------------------------------------------------- 区間表
# (id, 名前, 種類, 長さ or 角度, 半径 m, 高低差 m, 幅 m, バンク deg)
# 種類: 'S'=直線(長さ m)  'L'=左円弧(角度 deg)  'R'=右円弧(角度 deg)
# X(落下の斜め直線)と Y(アーチ橋の直線)は、1周が閉じる条件から解く
# 値はすべて V に置く(試算で差し替えやすくするため)。直線は長さ m、円弧は (角度 deg, 半径 m)
V = {
    "A": 120, "B": (100, 52), "C": 150, "D": (95, 24),
    "E1": 25, "E2": (35, 85), "E3": 20, "E4": (45, 75), "E5": 20, "E6": (25, 95), "F": 30,
    "G1": (90, 34), "G2": 20, "G3": (55, 32), "G5": (55, 36),
    "I1": 28, "I2": 38, "I3": 54, "J": 260,
}
# 高低差 m(合計 0 で1周が閉じる)
DZ = {
    "A": -1.0, "B": +1.0, "C": +18.5, "D": +3.5,
    "E1": +1.0, "E2": +1.5, "E3": +1.0, "E4": +1.5, "E5": +0.5, "E6": +0.5, "F": 0.0,
    "G1": -5.0, "G2": -2.0, "G3": -3.0, "G4": -5.0, "G5": -3.0, "H": -1.5,
    "I1": -2.5, "I2": -2.5, "I3": -2.0, "J": -1.5,
}
PARAM = V
FINISH = ("I1", "I2", "I3", "J", "A")   # 滑走路(すり鉢・最終直線・出口直線)。どの時代も硬い路面
FINISH_FLOOR = 0.70                # 滑走路のグリップ下限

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
CAR = dict(a0=7.5, vtop=41.0)          # 加速 a = a0 * (1 - (v/vtop)^2)。vtop 41 m/s = 91.7 mph
K_LAT, K_TRAC, K_BRAKE = 1.15, 0.75, 1.00
ERAS = [  # (id, 名前, 横グリップ, 縦グリップ, 最高速の倍率)
    ("ancient",   "古代(クロカン)",          0.60, 0.45, 1.00),
    ("medieval",  "中世(グラベル)",          0.66, 0.55, 1.00),
    ("earlymod",  "近世(石畳)",              0.72, 0.65, 1.00),
    ("y1980",     "1970-80年代(濡れた舗装)", 0.80, 0.80, 1.00),
    ("modern",    "現代(乾いた峠)",          1.00, 1.00, 1.00),
    ("nearfut",   "近未来(濡れた高架)",      0.90, 0.90, 1.00),
    ("farfut",    "超未来(磁力と光)",        1.20, 1.20, 1.00),   # 最高速は上げない(88 が「やっと届く速さ」のまま)
]

def grips(pts, mu_lat, mu_long):
    la, lo = [], []
    for p in pts:
        f = p["id"] in FINISH
        la.append(max(mu_lat, FINISH_FLOOR) if f else mu_lat)
        lo.append(max(mu_long, FINISH_FLOOR) if f else mu_long)
    return la, lo

def lap_profile(pts, mu_lat, mu_long, vtop_mul=1.0, boost=None, v_start=None, corner_mul=None):
    """速度プロファイル。
    boost(p, t, v) -> (最高速の倍率, 加速の倍率): スリップストリームやニトロ。
    corner_mul(p, t) -> コーナー限界速度の倍率(1未満で遅いラインを表す)。
    v_start を与えると、その速度で s=0(ゲート出口)を出る。"""
    n = len(pts)
    la, lo = grips(pts, mu_lat, mu_long)
    vlim = []
    for k, p in enumerate(pts):
        if p["R"] == 0:
            vlim.append(99.0)
        else:
            alat = la[k] * G * K_LAT + G * math.tan(math.radians(p["bank"]))
            vlim.append(math.sqrt(alat * abs(p["R"])))
    # 後退パス(ブレーキで間に合う速度)。ゲートはトンネルで区切られるので、周の継ぎ目はつながない
    env = vlim[:]
    for k in range(n - 1, -1, -1):
        nxt = env[k + 1] if k + 1 < n else 99.0
        b = lo[k] * G * K_BRAKE + 1.0 + G * pts[k]["grade"]
        env[k] = min(env[k], math.sqrt(nxt * nxt + 2 * max(b, 0.5) * pts[k]["ds"]))
    v = min(v_start if v_start else V88, 99.0)
    t = 0.0
    prof = []
    for k in range(n):
        p = pts[k]
        vm, am = boost(p, t, v) if boost else (1.0, 1.0)
        cm = corner_mul(p, t) if corner_mul else 1.0
        vt = CAR["vtop"] * vtop_mul * vm
        if v < vt:
            a = CAR["a0"] * am * (1 - (v / vt) ** 2)
        else:
            a = -3.0 * (v / vt - 1) * 10      # 最高速を超えていたら空気抵抗で落ちる
        a = min(a, lo[k] * G * K_TRAC * am)
        a -= G * p["grade"]
        vn = math.sqrt(max(v * v + 2 * a * p["ds"], 1.0))
        if k + 1 < n:
            cap = env[k + 1]
            if cm < 1.0 and pts[k + 1]["R"] != 0:
                cap = min(cap, vlim[k + 1] * cm)
            vn = min(vn, cap)
        prof.append(dict(s=p["s"], v=v, t=t, i=p["i"], id=p["id"], env=env[k]))
        t += p["ds"] / ((v + vn) / 2)
        v = vn
    return prof, t, v

def steady_lap(pts, mu_lat, mu_long, vtop_mul=1.0, **kw):
    """ゲート出口を 88 mph で出る1周(ワープ成功時の出口速度は 88 mph に固定)。"""
    return lap_profile(pts, mu_lat, mu_long, vtop_mul, v_start=V88, **kw)

def free_run_A(pts, mu_lat, mu_long):
    """出口直線で、88 mph のままブレーキを踏まずに走れる距離(第1コーナーに間に合う限界まで)。"""
    prof, _, _ = lap_profile(pts, mu_lat, mu_long, v_start=V88)
    for q in prof:
        if q["id"] != "A":
            break
        if q["env"] < V88:
            return q["s"]
    return float(V["A"])

def dist_to_88(v0, mu_long, slip=0.0, nitro=False, grade=-0.005, vtop_mul=1.0):
    """最終直線で v0 から 88 mph に届くまでの距離と時間。"""
    v, x, t, dt = max(v0, 0.5), 0.0, 0.0, 1 / 240
    nit = 1.78 if nitro else 0.0
    mu = max(mu_long, FINISH_FLOOR)
    while v < V88 and x < 3000:
        vm = (1 + slip) * (1.2 if nit > 0 else 1.0)
        am = (1 + slip) * (1.5 if nit > 0 else 1.0)
        vt = CAR["vtop"] * vtop_mul * vm
        a = CAR["a0"] * am * (1 - (v / vt) ** 2) if v < vt else 0.0
        a = min(a, mu * G * K_TRAC * am) - G * grade
        v += a * dt; x += v * dt; t += dt; nit -= dt
    return x, t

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
    print("id  名前          種類 長さm 半径m 角度 高低m 勾配%  幅m  入口 最低 最高 出口(mph) 通過秒 累計秒")
    rows = []
    for i, c in enumerate(o):
        ps = [q for q in prof if q["i"] == i]
        k1 = prof.index(ps[-1]) + 1
        t1 = prof[k1]["t"] if k1 < len(prof) else T
        vout = (prof[k1]["v"] if k1 < len(prof) else vend) / MPH
        vin = ps[0]["v"] / MPH
        vmin = min(min(q["v"] for q in ps) / MPH, vout); vmax = max(max(q["v"] for q in ps) / MPH, vout)
        rows.append(dict(id=c["id"], name=c["name"], kind=c["kind"], L=c["L"], R=c["R"], ang=c["ang"], dz=c["dz"],
                         grade=100 * c["dz"] / c["L"], w=c["w"], vin=vin, vmin=vmin, vmax=vmax, vout=vout,
                         dt=t1 - ps[0]["t"], t1=t1, s0=ps[0]["s"] - c["L"] / len(ps) / 2))
        r = rows[-1]
        print(f"{r['id']:<3} {r['name']:<10} {r['kind']} {r['L']:6.1f} {r['R']:5.0f} {r['ang']:4.0f} {r['dz']:+6.1f} {r['grade']:+6.1f} {r['w']:4.0f}"
              f"  {vin:4.0f} {vmin:4.0f} {vmax:4.0f} {vout:4.0f}      {r['dt']:5.2f} {r['t1']:6.2f}")
    print(f"理想ラップ {T:.2f} 秒 / 基準(理想×1.05) {T * 1.05:.2f} 秒 / ゲート通過 {vend / MPH:.1f} mph / 平均 {total / T / MPH:.1f} mph")

    print("\n=== 3. 時代ごとのラップ ===")
    era_rows = []
    for (eid, name, mla, mlo, vm) in ERAS:
        pr, T1, ve = steady_lap(pts, mla, mlo, vm)
        j = [q for q in pr if q["id"] == "J"]
        s88 = next((q["s"] for q in j if q["v"] >= V88), None)
        pct = (s88 - j[0]["s"]) / P["J"] * 100 if s88 else float('nan')
        vexit = j[0]["v"] / MPH
        vd = min(q["v"] for q in pr if q["id"] == "D") / MPH
        fr = free_run_A(pts, mla, mlo)
        era_rows.append(dict(id=eid, name=name, mu_lat=mla, mu_long=mlo, ideal=T1, par=T1 * 1.05, gate=ve / MPH, bowl_exit=vexit, pct88=pct, v_cut=vd, free_run=fr))
        print(f"{name:<22} 横{mla:.2f} 縦{mlo:.2f}  理想 {T1:5.2f}  基準 {T1 * 1.05:5.2f} 秒  切り通し {vd:4.1f} mph  "
              f"すり鉢出口 {vexit:4.1f} mph  88到達 最終直線の {pct:4.1f}%  ゲート {ve / MPH:5.1f} mph  出口直線の踏める距離 {fr:4.0f} m({fr / V88:.1f} 秒)")
    print(f"7時代の基準の平均 {sum(r['par'] for r in era_rows) / 7:.2f} 秒 / 最短 {min(r['par'] for r in era_rows):.2f} / 最長 {max(r['par'] for r in era_rows):.2f}")

    print(f"\n=== 4. 最終直線 {P['J']} m: 88 mph に届くまでの距離(1970-80年代) ===")
    labels = ["単独", "連結1(+2%)", "連結2(+4%)", "連結3(+8%)", "連結4(+10%)", "単独+ニトロ"]
    print("すり鉢出口   " + "   ".join(f"{l:<11}" for l in labels))
    gate_rows = []
    for v0mph in (0, 20, 30, 40, 45, 50, 55, 60):
        cells = []
        for slip, nit in ((0, False), (0.02, False), (0.04, False), (0.08, False), (0.10, False), (0, True)):
            x, t = dist_to_88(v0mph * MPH, 0.80, slip, nit)
            cells.append((x, x <= P["J"]))
        gate_rows.append((v0mph, cells))
        print(f"{v0mph:3d} mph     " + "   ".join(f"{x:4.0f} m {'○' if ok else '×'}   " for x, ok in cells))
    # 届く・届かないの境目の出口速度
    for name, slip, nit in (("単独", 0, False), ("連結1", 0.02, False), ("連結3", 0.08, False), ("単独+ニトロ1本", 0, True)):
        lo_, hi_ = 0.0, 70.0
        for _ in range(40):
            mid = (lo_ + hi_) / 2
            if dist_to_88(mid * MPH, 0.80, slip, nit)[0] <= P["J"]:
                hi_ = mid
            else:
                lo_ = mid
        print(f"  境目の出口速度 {name}: {hi_:.1f} mph")

    json.dump(dict(X=X, Y=Y, total=total, rows=rows, eras=era_rows, ideal80=T),
              open(sys.argv[1] if len(sys.argv) > 1 else "track_out.json", "w", encoding="utf-8"), ensure_ascii=False, indent=1)
