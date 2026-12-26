"""Build, verify, then publish the Windows x64 artifacts to the local release directory."""

from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
import zipfile
import pefile

ROOT = Path(__file__).resolve().parents[1]
VERSION = tomllib.loads((ROOT / "native/Cargo.toml").read_text(encoding="utf8"))[
    "workspace"
]["package"]["version"]
BASENAME = f"Inkdown-Native-{VERSION}-x64"
ICON = ROOT / "native/desktop/inkdown.ico"
STAGE = ROOT / "artifacts/native"
TARGET = ROOT / "release/native"
APPS = ["inkdown-native.exe", "inkdown-typeset.exe"]


def check_build_paths(file):
    """Catch local paths in Rust diagnostics, C assertion strings and notices."""
    roots = {ROOT, Path.home()}
    if os.environ.get("CARGO_HOME"):
        roots.add(Path(os.environ["CARGO_HOME"]).resolve())
    tokens = {
        variant.encode(encoding).lower()
        for root in roots
        if root.parent != root
        for value in [str(root).rstrip("/\\") + os.sep]
        for variant in (value, value.replace("\\", "/"), value.replace("\\", "\\\\"))
        for encoding in ("utf8", "utf-16-le")
    }
    data = file.read_bytes().lower()
    if any(token in data for token in tokens):
        raise RuntimeError(
            f"{file.name} includes a local build path. Rebuild with scripts/native.ps1."
        )


def check_pe(exe):
    check_build_paths(exe)
    pe = pefile.PE(str(exe), fast_load=True)
    keys = [
        pefile.DIRECTORY_ENTRY[k]
        for k in ("IMAGE_DIRECTORY_ENTRY_IMPORT", "IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT")
    ]
    pe.parse_data_directories(directories=keys)
    if pe.FILE_HEADER.Machine != 0x8664:
        raise RuntimeError(f"{exe} not x64")
    dependencies = []
    for key in ["DIRECTORY_ENTRY_IMPORT", "DIRECTORY_ENTRY_DELAY_IMPORT"]:
        dependencies.extend(d.dll.decode("ascii").lower() for d in getattr(pe, key, []))
    pe.close()
    forbidden = [
        "webview",
        "msedge",
        "webkit",
        "chrome",
        "libcef",
        "vcruntime",
        "msvcp140",
    ]
    if any(k in d for k in forbidden for d in dependencies):
        raise RuntimeError(f"Check external dependencies of {exe.name} {dependencies}")
    return sorted(set(dependencies))


def digest(p):
    with p.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def makensis():
    candidates = [
        os.environ.get("MAKENSIS"),
        ROOT / "src-tauri/target/.tauri/NSIS/makensis.exe",
        shutil.which("makensis"),
        Path(os.environ.get("ProgramFiles(x86)", "C:/Program Files (x86)"))
        / "NSIS"
        / "makensis.exe",
    ]
    for p in candidates:
        if p and Path(p).is_file():
            return Path(p).resolve()
    raise FileNotFoundError("Set MAKENSIS to the path of makensis.exe (NSIS 3).")


def installer(payload, outfile):
    args = [
        str(makensis()),
        "/V2",
        "/INPUTCHARSET",
        "UTF8",
        f"/DVERSION={VERSION}",
        f"/DOUTPUT={outfile}",
        f"/DPAYLOAD={payload}",
        f"/DICON={ICON}",
        str(ROOT / "native/packaging/installer.nsi"),
    ]
    subprocess.run(args, check=True)


def inventory(folder):
    return {p.name: digest(p) for p in folder.iterdir() if p.is_file()}


def test_uninstaller(exe, folder, stage):
    """Run the generated removal code only on an unregistered disposable copy."""
    tool = shutil.which("7z.exe")
    if not tool:
        print("Optional uninstaller extraction check skipped (7z.exe unavailable)")
        return
    # This test never runs /INTEGRATE. The uninstaller checks InstallLocation
    # before touching shortcuts or registrations. Refuse any path outside this
    # invocation's temporary package staging directory.
    if (
        stage.resolve().parent != STAGE.resolve()
        or not stage.name.startswith(("pkg-", "test-nsis-"))
        or folder.resolve().parent != stage.resolve()
        or folder.name != "首次解包"
        or exe.resolve().parent != stage.resolve()
    ):
        raise RuntimeError("Expected a private NSIS test copy")
    import winreg

    try:
        with winreg.OpenKey(
            winreg.HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Inkdown.Native",
            access=winreg.KEY_READ | winreg.KEY_WOW64_64KEY,
        ) as key:
            install_location = winreg.QueryValueEx(key, "InstallLocation")[0]
            if (
                install_location
                and Path(install_location).resolve() == folder.resolve()
            ):
                raise RuntimeError("Cannot test an installed copy")
    except FileNotFoundError:
        pass
    remove = folder / "uninstall.exe"
    data = subprocess.run(
        [tool, "e", "-so", str(exe), remove.name],
        stdout=subprocess.PIPE,
        check=True,
        timeout=60,
    ).stdout
    if not data.startswith(b"MZ"):
        raise RuntimeError("7-Zip could not reconstruct the NSIS uninstaller")
    with remove.open("xb") as output:
        output.write(data)
    note = folder / "测试笔记.md"
    note.write_text("保留文档", encoding="utf8")
    sub = folder / ".inkdown"
    sub.mkdir()
    sample = sub / "library.db"
    sample.write_bytes(b"sentinel")
    marker = folder / ".inkdown-native"
    valid = marker.read_bytes()
    command = subprocess.list2cmdline([str(remove), "/S"]) + " _?=" + str(folder)
    marker.write_bytes(b"wrong package")
    before = inventory(folder)
    if subprocess.run(command, timeout=40).returncode != 3 or before != inventory(
        folder
    ):
        raise RuntimeError("Uninstaller did not refuse a mismatched marker")
    marker.write_bytes(valid)
    subprocess.run(command, check=True, timeout=40)
    # _?= runs directly so the locked uninstaller itself can remain.
    remaining = set(inventory(folder))
    if not remaining.issubset({note.name, remove.name}) or (
        note.read_text(encoding="utf8") != "保留文档"
        or sample.read_bytes() != b"sentinel"
    ):
        raise RuntimeError("Unexpected NSIS removal results")
    print(
        "Verified unregistered removal preserves Markdown and .inkdown data", flush=True
    )


def extract_test(exe, payload, stage):
    def extract(dest, expected_code):
        # /PORTABLE suppresses ALL registration, shortcuts and uninstaller writes.
        command = (
            subprocess.list2cmdline([str(exe), "/S", "/PORTABLE"]) + " /D=" + str(dest)
        )
        result = subprocess.run(command, timeout=120)
        if result.returncode != expected_code:
            raise RuntimeError(
                f"NSIS {dest.name} returned {result.returncode}, expected {expected_code}"
            )

    protected = stage / "其他资料"
    protected.mkdir()
    (protected / "README.md").write_text("个人说明", encoding="utf8")
    for invalid in [False, True]:
        if invalid:
            (protected / ".inkdown-native").write_text("unrelated", encoding="utf8")
        before = inventory(protected)
        extract(protected, 3)
        if inventory(protected) != before:
            raise RuntimeError("NSIS modified an unrelated directory")

    only_folder = stage / "包含资料夹"
    (only_folder / "笔记").mkdir(parents=True)
    extract(only_folder, 3)
    if inventory(only_folder) or not (only_folder / "笔记").is_dir():
        raise RuntimeError("NSIS did not preserve an existing folder")

    new_folder = stage / "首次解包"
    extract(new_folder, 0)
    if inventory(new_folder) != inventory(payload):
        raise RuntimeError("NSIS extraction to new path mismatch")
    test_uninstaller(exe, new_folder, stage)

    dest = stage / "测试 安装包"
    dest.mkdir()
    for _ in range(2):
        extract(dest, 0)
        if inventory(dest) != inventory(payload):
            raise RuntimeError("NSIS extraction mismatch")
    print(
        "Verified NSIS /PORTABLE empty folder, reinstall and occupied path protection",
        flush=True,
    )
    return dest


def publish(src, dest):
    if dest.exists():
        prev = inventory(dest) if dest.is_dir() else None
        if (
            not prev
            or set(prev) != set(inventory(src))
            or prev.get(".inkdown-native") != digest(src / ".inkdown-native")
        ):
            raise RuntimeError(f"Destination contains unknown files: {dest}")
    dest.mkdir(exist_ok=True)
    for file in src.iterdir():
        os.replace(file, dest / file.name)
    src.rmdir()


def main(binary_dir):
    STAGE.mkdir(exist_ok=True, parents=True)
    TARGET.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(prefix="pkg-", dir=STAGE) as tmp:
        stage = Path(tmp)
        payload = stage / BASENAME
        payload.mkdir()
        dependencies = {}
        for f in APPS:
            src = binary_dir / f
            dependencies[f] = check_pe(src)
            shutil.copy2(src, payload / f)
        (STAGE / "pe-imports.json").write_text(
            json.dumps(dependencies, indent=2), encoding="utf8"
        )
        shutil.copy2(ROOT / "native/packaging/README.md", payload / "README.md")
        shutil.copy2(ROOT / "LICENSE", payload / "LICENSE")
        (payload / ".inkdown-native").write_text(
            "Inkdown Native " + VERSION, encoding="utf8"
        )
        metadata = stage / "metadata.json"
        with metadata.open("wb") as f:
            subprocess.run(
                [
                    "cargo",
                    "metadata",
                    "--offline",
                    "--locked",
                    "--format-version",
                    "1",
                    "--filter-platform",
                    "x86_64-pc-windows-msvc",
                    "--manifest-path",
                    str(ROOT / "native/Cargo.toml"),
                ],
                stdout=f,
                check=True,
            )
        subprocess.run(
            [
                sys.executable,
                str(ROOT / "scripts/native-notices.py"),
                str(metadata),
                str(payload / "THIRD_PARTY_NOTICES.txt"),
            ],
            check=True,
        )
        for item in payload.iterdir():
            if item.name not in APPS:
                check_build_paths(item)
        archive = stage / (BASENAME + "-portable.zip")
        with zipfile.ZipFile(
            archive, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=7
        ) as bundle:
            for f in sorted(payload.iterdir()):
                bundle.write(f, BASENAME + "/" + f.name)
        with zipfile.ZipFile(archive) as bundle:
            if bundle.testzip() is not None:
                raise RuntimeError("Damaged ZIP")
            for f in payload.iterdir():
                if hashlib.sha256(
                    bundle.read(BASENAME + "/" + f.name)
                ).hexdigest() != digest(f):
                    raise RuntimeError("ZIP file mismatch")
        setup = stage / (BASENAME + "-setup.exe")
        installer(payload, setup)
        check_build_paths(setup)
        app = extract_test(setup, payload, stage)
        env = dict(
            os.environ,
            WEBVIEW2_BROWSER_EXECUTABLE_FOLDER=str(stage / "no-webview"),
            WEBVIEW2_USER_DATA_FOLDER=str(stage / "no-browser-profile"),
        )
        for script, extra in [
            ("check-native-workflows.py", []),
            ("check-native-workflows.py", ["features"]),
            ("check-native-restart.py", []),
        ]:
            subprocess.run(
                [
                    sys.executable,
                    str(ROOT / "scripts" / script),
                    str(app / APPS[0]),
                    *extra,
                ],
                env=env,
                check=True,
                timeout=180,
            )
        subprocess.run(
            [
                sys.executable,
                str(ROOT / "scripts/check-typeset.py"),
                str(app / APPS[1]),
            ],
            env=env,
            check=True,
            timeout=125,
        )
        if (stage / "no-browser-profile").exists():
            raise RuntimeError("Unexpected browser profile")
        checksums = stage / (BASENAME + "-SHA256SUMS.txt")
        probe = stage / "verify-native-windows.ps1"
        shutil.copy2(ROOT / "scripts" / probe.name, probe)
        files = [archive, setup, probe, *sorted(payload.iterdir())]
        checksums.write_text(
            "".join(
                digest(f) + "  " + f.relative_to(stage).as_posix() + "\n" for f in files
            ),
            encoding="utf8",
            newline="\n",
        )
        publish(payload, TARGET / BASENAME)
        for f in (setup, archive, probe, checksums):
            os.replace(f, TARGET / f.name)
            print((TARGET / f.name).relative_to(ROOT))
        print("Verified and staged native release.")


if __name__ == "__main__":
    os.chdir(ROOT)
    main(Path(sys.argv[1]).resolve())
