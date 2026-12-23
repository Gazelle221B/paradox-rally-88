"""手元の素材を調べて catalog.json と中身の一覧を作る。sources.tsv に無いものは無視する。"""
import concurrent.futures, json, sys, tarfile, zipfile
from asset import CATALOG, HERE, ROOTS, STATE, local, sha


def contents(p):
    if p.suffix == ".zip":
        with zipfile.ZipFile(p) as z:
            return [f"{i.file_size}\t{i.filename}" for i in z.infolist() if not i.is_dir()]
    size, name = {}, {}
    with tarfile.open(p, "r|gz") as t:
        for m in t:
            d, _, b = m.name.removeprefix("./").partition("/")
            if b == "asset":
                size[d] = m.size
            elif b == "pathname":
                name[d] = t.extractfile(m).read().split(b"\n")[0].decode("utf-8", "replace")
    return sorted(f"{size[d]}\t{n}" for d, n in name.items() if d in size)


def one(row):
    name, root, era, title, licence, url, pattern = row
    old = known.get(name)
    if pattern.endswith(".zip") or "/" in pattern:
        hits = [ROOTS[root] / pattern]
    else:
        hits = list(ROOTS[root].rglob(pattern))
    hits = [h for h in hits if h.is_file()]
    if len(hits) != 1:
        return old, f"{name}: {len(hits)}件見つかった"
    p = hits[0]
    a = dict(name=name, root=root, era=era, title=title, licence=licence, url=url,
             path=p.relative_to(ROOTS[root]).as_posix(), size=p.stat().st_size)
    listing = STATE / "contents" / f"{name}.txt"
    if old and old["size"] == a["size"] and old["path"] == a["path"] and listing.exists():
        return a | {"sha256": old["sha256"], "files": old["files"]}, None
    try:
        c = contents(p)
    except Exception as e:
        return old, f"{name}: 壊れている可能性 {e}"
    listing.parent.mkdir(parents=True, exist_ok=True)
    listing.write_text("\n".join(c), encoding="utf-8")
    return a | {"sha256": sha(p), "files": len(c)}, None


sys.stdout.reconfigure(encoding="utf-8")
known = {a["name"]: a for a in json.loads(CATALOG.read_text(encoding="utf-8"))["assets"]} if CATALOG.exists() else {}
rows = [l.split("\t") for l in (HERE / "sources.tsv").read_text(encoding="utf-8").splitlines() if l and l[0] != "#"]
with concurrent.futures.ThreadPoolExecutor(6) as ex:
    out = list(ex.map(one, rows))
CATALOG.write_text(json.dumps({"assets": [a for a, _ in out if a]}, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
print(len([a for a, _ in out if a]), "件")
for _, e in out:
    if e:
        print(e)
