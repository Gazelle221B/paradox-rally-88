"""リポジトリの検査。標準ライブラリだけで動く。 python tools/check_repo.py

- Markdown の相対リンクの行き先があるか
- Python の文法が通るか
- 素材・音源・鍵・大きすぎるファイルが混ざっていないか
"""
import pathlib, re, subprocess, sys, urllib.parse

ROOT = pathlib.Path(__file__).resolve().parent.parent
BLOCKED = set(".unitypackage .fbx .glb .gltf .blend .vrm .vroid .pak .wav .flac .mp3 .ogg .m4a .mp4 .mov .webm .exr .hdr .psd .tga .tif .zip .7z .pem .key".split())
MAX = 5_000_000
SECRET = re.compile(r"ghp_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|sk-[A-Za-z0-9_-]{30,}|AKIA[A-Z0-9]{16}|-----BEGIN [A-Z ]*PRIVATE KEY")
LINK = re.compile(r"\]\(\s*<?([^)\s>]+)>?[^)]*\)")


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    out = subprocess.run(["git", "-C", str(ROOT), "ls-files", "-z", "--cached", "--others", "--exclude-standard"], capture_output=True, check=True).stdout
    files = [ROOT / f for f in out.decode("utf-8").split("\0") if f]
    bad = []
    for f in files:
        if not f.is_file():
            continue
        name = f.relative_to(ROOT).as_posix()
        if f.suffix.lower() in BLOCKED or (f.name.startswith(".env") and f.name != ".env.example"):
            bad.append(f"{name}: リポジトリに入れない種類のファイル")
        if f.stat().st_size > MAX:
            bad.append(f"{name}: 5MB を超えている")
            continue
        try:
            text = f.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        if SECRET.search(text):
            bad.append(f"{name}: 鍵やトークンらしい文字列がある")
        if f.suffix == ".py":
            try:
                compile(text, name, "exec")
            except SyntaxError as e:
                bad.append(f"{name}:{e.lineno}: {e.msg}")
        if f.suffix == ".md":
            body = re.sub(r"^(```|~~~).*?^\1", "", text, flags=re.M | re.S)
            for link in LINK.findall(body):
                path = urllib.parse.unquote(link.split("#")[0])
                if not path or re.match(r"[a-z][a-z0-9+.-]*:", link, re.I):
                    continue
                if not (f.parent / path).exists():
                    bad.append(f"{name}: リンク切れ {link}")
    print("\n".join(bad) or f"問題なし({len(files)} ファイル)")
    return bool(bad)


if __name__ == "__main__":
    sys.exit(main())
