"""Build a local inventory and deduplicated notices from the locked Windows graph.
No network or external license service is used when packaging.
"""

from pathlib import Path
import sys
import hashlib
import json
import re
from collections import defaultdict

ROOT = Path(__file__).resolve().parents[1]
WIN_GRAPH = re.compile(r"^(?:webview2(?:-com.*)?|tauri(?:-.+)?|wry|cef(?:-.+)?)$", re.I)
LEGAL = re.compile(
    r"^(?:licen[sc]es?|copying|notice|unlicense|copyright|authors|exceptions?)(?:$|[-._])",
    re.I,
)


def read(path):
    return (
        path.read_text(encoding="utf-8-sig", errors="replace")
        .replace("\r\n", "\n")
        .strip()
    )


def main(metadata, dest):
    data = json.loads(read(metadata))
    packages = [p for p in data["packages"] if p["source"]]
    packages.sort(key=lambda p: (p["name"], p["version"]))
    texts = {}
    sources = defaultdict(set)
    descriptions = []

    def add(text, package):
        if not text:
            return
        content = text.replace("\r\n", "\n").strip()
        key = hashlib.sha256(content.encode()).hexdigest()
        texts[key] = content
        sources[key].add(package)
        return key

    for p in packages:
        name = p["name"]
        if WIN_GRAPH.fullmatch(name):
            raise RuntimeError("Unexpected browser dependency " + name)
        base = Path(p["manifest_path"]).parent
        label = name + " " + p["version"]
        files = [
            f
            for f in base.rglob("*")
            if LEGAL.match(f.name)
            and f.is_file()
            and f.suffix.lower() not in (".rs", ".png", ".html", ".json", ".svg")
            and f.stat().st_size < 512 * 1024
        ]
        if p["license_file"]:
            files.append(base / p["license_file"])
        supplement = ROOT / "native" / "packaging" / "licenses" / (name + ".txt")
        if supplement.exists():
            files.append(supplement)
        refs = []
        for file in sorted(set(files)):
            body = read(file)
            if len(body) < 30 or "\0" in body:
                continue
            refs.append(add(body, label))
        who = ", ".join(p["authors"])
        if name == "seahash":
            terms = read(ROOT / "LICENSE")
            terms = terms[terms.index("Permission is hereby granted") :]
            refs.append(
                add(
                    "SeaHash contributors (Cargo.toml) · "
                    + who
                    + "\nMIT License\n\n"
                    + terms,
                    label,
                )
            )
        if name == "option-ext":
            # Include the unmodified corresponding source with its MPL notice.
            original = []
            for src in [
                base / "Cargo.toml.orig",
                *sorted((base / "src").rglob("*.rs")),
            ]:
                original.append(src.relative_to(base).as_posix() + "\n\n" + read(src))
            refs.append(
                add(
                    "option-ext 0.2.0 | unmodified source\n\n" + "\n\n".join(original),
                    label,
                )
            )
        descriptions.append((p, label, who, refs))

    def notice_for(package, pattern):
        for p, label, who, refs in descriptions:
            if p["name"] != package:
                continue
            for key in refs:
                if pattern in texts[key]:
                    return key
        raise ValueError(package)

    for p, label, who, refs in descriptions:
        if not refs:
            if "Apache-2.0" in p["license"]:
                key = notice_for("gpui", "Apache License")
            elif p["name"].startswith("rust-i18n"):
                key = notice_for("rust-i18n", "Permission is hereby granted")
            elif p["name"] == "roman-numerals-rs":
                key = notice_for("notify", "CC0")
            else:
                raise RuntimeError(
                    f"Check missing license for {label} ({p['license']})"
                )
            refs.append(key)
            sources[key].add(label)
    assert any("SIL OPEN FONT LICENSE" in t for t in texts.values())
    assert any("Lucide" in t for t in texts.values())
    out = [
        "墨页原生版 · Inkdown Native 1.0.0-rc.1",
        "第三方组件与许可声明 / Third-party notices",
        "",
        "This inventory includes the resolved Windows build graph, including tools and build dependencies.",
        "Versions are locked in native/Cargo.lock. The original component authors retain their rights.",
        "License texts with identical contents are included once, followed by the corresponding notices.",
        "SQLite is bundled through libsqlite3-sys. The SQLite core is dedicated to the public domain.",
        "The package includes the Lucide notices from gpui-kit-assets and embedded font notices from typst-assets.",
        "The corresponding MPL source of option-ext is reproduced unchanged below.",
        "",
    ]
    for p, label, who, refs in descriptions:
        url = p["repository"] or (
            "https://crates.io/crates/" + p["name"] + "/" + p["version"]
        )
        out.extend([label + "  ·  " + str(p["license"]), url])
        if who:
            out.append(who)
        out.extend(["   ".join(f"[{r[:12]}]" for r in sorted(set(refs))), ""])
    for key, t in sorted(texts.items()):
        out.extend(
            [
                "=" * 72,
                "[" + key[:12] + "]",
                "  |  ".join(sorted(sources[key])),
                "",
                t,
                "",
            ]
        )
    dest.write_text("\n".join(out), encoding="utf-8", newline="\n")
    print(
        f"{len(packages)} dependencies, {len(texts)} distinct license, source and notice texts"
    )


if __name__ == "__main__":
    main(Path(sys.argv[1]), Path(sys.argv[2]))
