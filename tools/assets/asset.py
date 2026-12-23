"""素材を手元と Google ドライブの間で出し入れする。素材そのものは Git に入れない。

  python tools/assets/asset.py status             一覧と空き容量
  python tools/assets/asset.py get <名前…>        手元に無ければドライブから戻す(ハッシュで確認)
  python tools/assets/asset.py put [<名前…>]      ドライブへ控えを作る(省略時は、D ドライブの手持ちを除く全部)
  python tools/assets/asset.py evict <名前…>      控えの同期を確かめてから、手元だけ消す
  python tools/assets/asset.py trim --free 80     空きが 80GB になるまで、大きい順に evict
  python tools/assets/asset.py pin / unpin <名前…>  trim の対象から外す / 戻す
  python tools/assets/asset.py find <語>          パッケージの中身をファイル名で探す(手元に無くても使える)
"""
import argparse, hashlib, json, os, pathlib, shutil, sys, time

HERE = pathlib.Path(__file__).parent
CATALOG = HERE / "catalog.json"
ROOTS = {
    "store": pathlib.Path(os.environ.get("ASSETSTORE_CACHE_PATH", "G:/AssetStoreCache")) / "Asset Store-5.x",
    "owned": pathlib.Path(os.environ.get("PR88_OWNED", "D:/UnityCache/Roaming/Asset Store-5.x")),
    "cc0": pathlib.Path(os.environ.get("PR88_CC0", "G:/AssetBankWork/pr88/cc0")),
}
DRIVE = pathlib.Path(os.environ.get("PR88_DRIVE", "I:/マイドライブ/PARADOX RALLY 88/Assets"))
STATE = pathlib.Path(os.environ.get("PR88_STATE", "G:/AssetBankWork/pr88/asset-state"))
GB = 1e9


def load():
    return {a["name"]: a for a in json.loads(CATALOG.read_text(encoding="utf-8"))["assets"]}


def local(a):
    return ROOTS[a["root"]] / a["path"]


def cloud(a):
    return DRIVE / a["root"] / a["path"]


def sha(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        while b := f.read(1 << 22):
            h.update(b)
    return h.hexdigest()


def same(p, a):
    return p.is_file() and p.stat().st_size == a["size"] and sha(p) == a["sha256"]


def synced(p):
    """Drive for desktop は、送信が終わったファイルにだけ本物の ID を付ける。"""
    try:
        with open(f"{p}:user.drive.id", encoding="utf-8") as f:
            i = f.read().strip()
        return bool(i) and not i.startswith("local")
    except OSError:
        return False


def copy(src, dst, a):
    dst.parent.mkdir(parents=True, exist_ok=True)
    if shutil.disk_usage(dst.anchor).free < a["size"] + 5 * GB:
        sys.exit(f"空き容量が足りません: {dst.anchor}  先に trim してください")
    part = dst.with_name(dst.name + ".part")
    shutil.copyfile(src, part)
    # Drive for desktop は書いた直後に短いサイズを返すことがあるので、少し待って確かめ直す
    for wait in (0, 3, 10, 30, 60):
        time.sleep(wait)
        if same(part, a):
            break
    else:
        part.unlink()
        sys.exit(f"内容が一致しません: {a['name']}")
    os.replace(part, dst)


def pins():
    p = STATE / "pins.json"
    return set(json.loads(p.read_text(encoding="utf-8"))) if p.exists() else set()


def put(a):
    c = cloud(a)
    if c.is_file() and c.stat().st_size == a["size"]:
        return print("控えあり ", a["name"])
    if not same(local(a), a):
        return print("手元に正しいファイルが無い ", a["name"])
    copy(local(a), c, a)
    print("控えた   ", a["name"])


def get(a):
    if local(a).is_file() and local(a).stat().st_size == a["size"]:
        return print("手元にある", local(a))
    if not cloud(a).is_file():
        return print("控えが無い。商品ページの Open in Unity から取り直す:", a["url"])
    copy(cloud(a), local(a), a)
    print("戻した   ", local(a))


def evict(a):
    if not local(a).is_file():
        return False
    if a["name"] in pins():
        print("固定中   ", a["name"])
        return False
    if not synced(cloud(a)) or not same(cloud(a), a):
        print("控えの送信が終わっていないので残す ", a["name"])
        return False
    local(a).unlink()
    print("手元から消した", a["name"])
    return True


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("cmd", choices="status get put evict trim pin unpin find".split())
    p.add_argument("names", nargs="*")
    p.add_argument("--free", type=float, default=80)
    o = p.parse_args()
    cat = load()
    if o.cmd == "find":
        for a in cat.values():
            f = STATE / "contents" / f"{a['name']}.txt"
            for line in f.read_text(encoding="utf-8").splitlines() if f.exists() else []:
                if all(w.lower() in line.lower() for w in o.names):
                    print(a["name"], line, sep="\t")
        return
    bad = [n for n in o.names if n not in cat]
    if bad:
        sys.exit(f"一覧に無い名前: {bad}")
    sel = [cat[n] for n in o.names]
    if o.cmd == "status":
        pin = pins()
        for a in sel or cat.values():
            here = "手元" if local(a).is_file() else "  - "
            up = "控え済" if synced(cloud(a)) else "送信中" if cloud(a).is_file() else "控え無"
            print(f"{here} {up} {'固定' if a['name'] in pin else '    '} {a['size'] / GB:6.2f}GB  {a['name']:<28}{a['title']}")
        for r in ROOTS.values():
            if pathlib.Path(r.anchor).exists():
                print(f"空き {r.anchor} {shutil.disk_usage(r.anchor).free / GB:.0f}GB")
    elif o.cmd == "put":
        for a in sel or [a for a in cat.values() if a["root"] != "owned"]:
            put(a)
    elif o.cmd in ("pin", "unpin"):
        s = pins() | set(o.names) if o.cmd == "pin" else pins() - set(o.names)
        STATE.mkdir(parents=True, exist_ok=True)
        (STATE / "pins.json").write_text(json.dumps(sorted(s)), encoding="utf-8")
    elif o.cmd == "trim":
        for a in sorted((a for a in cat.values() if a["root"] == "store"), key=lambda a: -a["size"]):
            if shutil.disk_usage(ROOTS["store"].anchor).free >= o.free * GB:
                break
            evict(a)
        print(f"空き {shutil.disk_usage(ROOTS['store'].anchor).free / GB:.0f}GB")
    else:
        if not sel:
            sys.exit("名前を指定してください")
        for a in sel:
            {"get": get, "evict": evict}[o.cmd](a)


if __name__ == "__main__":
    main()
