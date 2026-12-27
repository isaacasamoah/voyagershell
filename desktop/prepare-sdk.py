import hashlib
import io
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import urllib.request

ROOT = Path(__file__).resolve().parent.parent
REVISION = "944803984cf0ba3111861d6e1aa9d6265c109ff9"
URL = "https://github.com/longbridge/gpui-kit"
PATCHES = (
    ROOT / "desktop" / "patches" / "gpui-shell-native-overlay.patch",
    ROOT / "desktop" / "patches" / "gpui-shell-engine-limits.patch",
    ROOT / "desktop" / "patches" / "gpui-shell-window-drag.patch",
)
CHECKOUT = (
    Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache")
    / "voyagershell"
    / "sdk"
    / f"{REVISION}-"
    f"{hashlib.sha256(b''.join(p.read_bytes() for p in PATCHES)).hexdigest()[:12]}"
)
CONFIG = ROOT / ".cargo" / "config.toml"
TARGETS = ROOT / "target"
SOURCE = "crates/shell/src"
ADDED_TEST = re.compile(
    r"#\[(?:\w+::)?test\b[^\]]*\](?:\s*#\[[^\]]*\])*\s*(?:async\s+)?fn\s+(\w+)"
)
RESULT = re.compile(r"^test (.+) \.\.\. (\w+)")
HERMETIC_GIT = {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull}
PACKAGES = {
    "gpui-base": "base",
    "gpui-fps": "fps",
    "gpui-kit": "kit",
    "gpui-shell": "shell",
}
LINUX_VERSION = "0.3.10"
LINUX_SHA256 = "7c6ffd2dce7b75cce0bb3382994912f84c2a05389a4a236bb8bd72cb098fc083"
LINUX_PATCHES = (
    ROOT / "desktop" / "patches" / "gpui-linux-mailbox.patch",
    ROOT / "desktop" / "patches" / "gpui-linux-monitor-clock.patch",
)
LINUX_SOURCE = CHECKOUT.parent / (
    f"gpui-pre-linux-{LINUX_VERSION}-"
    f"{hashlib.sha256(b''.join(p.read_bytes() for p in LINUX_PATCHES)).hexdigest()[:12]}"
)

WORKFLOW = ROOT / ".github" / "workflows" / "checks.yml"
LINK_LIBRARIES = ("xkbcommon", "xkbcommon-x11")
LIBRARY_FOLDERS = (
    "/usr/lib64",
    "/usr/lib",
    "/usr/lib/x86_64-linux-gnu",
    "/usr/lib/aarch64-linux-gnu",
    "/lib64",
    "/lib",
)


def toolchain_problems(environment):
    pinned = re.search(r"^\s*ZIG_VERSION:\s*(\S+)\s*$", WORKFLOW.read_text(), re.M)
    wanted = pinned.group(1)
    problems = []
    zig = shutil.which("zig", path=environment.get("PATH"))
    if zig is None:
        problems.append(
            f"zig is not on PATH. libghostty-vt-sys builds with Zig {wanted}, "
            "the version .github/workflows/checks.yml pins"
        )
    else:
        found = subprocess.run([zig, "version"], capture_output=True, text=True)
        if found.stdout.strip() != wanted:
            problems.append(
                f"{zig} is Zig {found.stdout.strip() or 'of an unknown version'}, "
                f"not {wanted}, the version .github/workflows/checks.yml pins"
            )
    if sys.platform.startswith("linux"):
        folders = [
            folder
            for folder in environment.get("LIBRARY_PATH", "").split(":")
            if folder
        ] + list(LIBRARY_FOLDERS)
        for name in LINK_LIBRARIES:
            if not any((Path(folder) / f"lib{name}.so").exists() for folder in folders):
                problems.append(
                    f"the linker cannot find lib{name}.so. Install the development "
                    "package that .github/native-apt-packages.txt names, or add a "
                    "folder holding it to LIBRARY_PATH"
                )
    return problems


def prepare_linux(check):
    name = f"gpui-pre-linux-{LINUX_VERSION}"
    cargo = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    cached = list((cargo / "registry" / "cache").glob(f"*/{name}.crate"))
    if cached:
        archive = cached[0].read_bytes()
    else:
        with urllib.request.urlopen(
            f"https://static.crates.io/crates/gpui-pre-linux/{name}.crate", timeout=30
        ) as response:
            archive = response.read()
    if hashlib.sha256(archive).hexdigest() != LINUX_SHA256:
        raise RuntimeError("Native Linux source differs from the pinned archive")
    with tempfile.TemporaryDirectory(prefix="voyager-platform-") as directory:
        with tarfile.open(fileobj=io.BytesIO(archive)) as package:
            package.extractall(directory, filter="data")
        source = Path(directory) / name
        subprocess.run(
            ["git", "apply", *(str(p) for p in LINUX_PATCHES)], cwd=source, check=True
        )
        expected = {p.relative_to(source): p.read_bytes() for p in source.rglob("*") if p.is_file()}
        if LINUX_SOURCE.exists():
            actual = {
                p.relative_to(LINUX_SOURCE): p.read_bytes()
                for p in LINUX_SOURCE.rglob("*") if p.is_file()
            }
            if actual != expected:
                raise RuntimeError("Preserving modified native Linux source")
        elif check:
            raise RuntimeError("Native Linux source is not prepared")
        else:
            LINUX_SOURCE.parent.mkdir(parents=True, exist_ok=True)
            shutil.copytree(source, LINUX_SOURCE)


def git(*args, env=None):
    return subprocess.check_output(
        ["git", "-C", str(CHECKOUT), *args], text=True, env=env
    )


def reviewed_tree():
    with tempfile.TemporaryDirectory(prefix="voyager-sdk-index-") as directory:
        env = {**os.environ, "GIT_INDEX_FILE": str(Path(directory) / "index")}
        git("read-tree", REVISION, env=env)
        git("apply", "--cached", *(str(p) for p in PATCHES), env=env)
        return git("write-tree", env=env).strip()


def generated_by_older_patches(existing, config):
    cache = re.escape(str(CHECKOUT.parent))
    shape = lambda text: re.sub(cache + r'/[^"]+', "SDK", text)
    return shape(existing) == shape(config)


def prepare(check):
    problems = toolchain_problems(os.environ)
    if problems:
        raise RuntimeError("Build toolchain: " + "; ".join(problems))
    previous = f'[patch."{URL}"]\n' + "".join(
        f"{package} = {{ path = {json.dumps(str(CHECKOUT / 'crates' / folder))} }}\n"
        for package, folder in PACKAGES.items()
    )
    config = previous + (
        '\n[patch.crates-io]\n'
        f'gpui-pre-linux = {{ path = {json.dumps(str(LINUX_SOURCE))} }}\n'
    )
    existing = CONFIG.read_text() if CONFIG.exists() else None
    stale = (
        existing is not None
        and existing != config
        and generated_by_older_patches(existing, config)
    )
    if stale and check:
        raise RuntimeError(
            f"{CONFIG} points at an SDK prepared from an older patch list, so builds "
            "would miss newer patches. Run python3 desktop/prepare-sdk.py to refresh it."
        )
    if existing is not None and existing != config and not stale and (check or existing != previous):
        raise RuntimeError(f"Preserving existing Cargo configuration: {CONFIG}")
    if not CHECKOUT.exists():
        if check:
            raise RuntimeError(
                "Native SDK is not prepared; run python3 desktop/prepare-sdk.py"
            )
        CHECKOUT.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            ["git", "clone", "--filter=blob:none", "--no-checkout", URL, str(CHECKOUT)],
            check=True,
        )
        subprocess.run(
            ["git", "-C", str(CHECKOUT), "checkout", "--detach", REVISION], check=True
        )
    if git("rev-parse", "HEAD").strip() != REVISION:
        raise RuntimeError("Native SDK revision differs from the pinned source")
    if git("ls-files", "--others", "--exclude-standard").strip():
        raise RuntimeError(
            "Native SDK contains untracked source; preserving it unchanged"
        )
    if not git("diff", "--binary", "HEAD") and not check:
        git("apply", *(str(p) for p in PATCHES))
    if git("diff", "--binary", reviewed_tree()):
        raise RuntimeError("Native SDK differs from the reviewed overlay patches")
    prepare_linux(check)
    if existing != config:
        if check:
            raise RuntimeError("Native SDK Cargo configuration is missing")
        if (CONFIG.read_text() if CONFIG.exists() else None) != existing:
            raise RuntimeError(f"Preserving changed Cargo configuration: {CONFIG}")
        CONFIG.parent.mkdir(parents=True, exist_ok=True)
        with CONFIG.open("x" if existing is None else "w") as file:
            file.write(config)
    print(
        f"Native SDK ready: {REVISION}, reviewed overlay patches, coherent shared crates"
    )


def shipped_features():
    shell = tomllib.loads((ROOT / "desktop" / "Cargo.toml").read_text())[
        "dependencies"
    ]["gpui-shell"]
    defaults = [] if shell.get("default-features", True) else ["--no-default-features"]
    return [*defaults, "--features", ",".join(shell.get("features", []))]


def patched_files_and_added_tests():
    tree = reviewed_tree()
    added = "\n".join(
        line[1:]
        for line in git("diff", "-U0", REVISION, tree).splitlines()
        if line.startswith("+") and not line.startswith("+++")
    )
    return git("diff", "--name-only", REVISION, tree).split(), set(
        ADDED_TEST.findall(added)
    )


def defining_file(test):
    modules = test.split("::")[:-1]
    for end in range(len(modules), 0, -1):
        base = f"{SOURCE}/{'/'.join(modules[:end])}"
        for candidate in (f"{base}.rs", f"{base}/mod.rs"):
            if (CHECKOUT / candidate).exists():
                return candidate
    return f"{SOURCE}/lib.rs"


def bare(test):
    return test.rsplit("::", 1)[-1]


def libtest(target, *arguments, echo=False):
    cargo = ["cargo", "test", "--locked", "-p", "gpui-shell", *shipped_features()]
    target_dir = TARGETS / f"sdk-{CHECKOUT.name}"
    with subprocess.Popen(
        [*cargo, target, "--", *arguments],
        cwd=CHECKOUT,
        env={**os.environ, **HERMETIC_GIT, "CARGO_TARGET_DIR": str(target_dir)},
        stdout=subprocess.PIPE,
        text=True,
    ) as process:
        lines = []
        for line in process.stdout:
            lines.append(line)
            if echo:
                sys.stdout.write(line)
    return process.returncode, lines


def test():
    prepare(True)
    files, added = patched_files_and_added_tests()
    unmapped = [
        name
        for name in files
        if not (name.startswith(SOURCE + "/") and name.endswith(".rs"))
    ]
    if unmapped:
        raise RuntimeError(f"--test cannot map these patched files: {unmapped}")
    for other in TARGETS.glob("sdk-*"):
        if other.name != f"sdk-{CHECKOUT.name}":
            shutil.rmtree(other)
    code, lines = libtest("--lib", "--list")
    if code:
        return code
    listed = [
        line.removesuffix(": test\n") for line in lines if line.endswith(": test\n")
    ]
    selected = [name for name in listed if defining_file(name) in files]
    missing = added - {bare(name) for name in selected}
    if not selected or missing:
        raise RuntimeError(
            f"The patches add tests that the listing lacks: {sorted(missing)}"
        )
    code, lines = libtest("--lib", "--exact", *selected, echo=True)
    if code:
        return code
    results = dict(found.groups() for found in map(RESULT.match, lines) if found)
    unproven = [
        name
        for name in selected
        if results.get(name) != "ok"
        and (bare(name) in added or results.get(name) != "ignored")
    ]
    if unproven:
        raise RuntimeError(f"These patched tests did not pass: {unproven}")
    print(f"Patched tests passed: {len(selected)} in {len(files)} files")
    return libtest("--doc", echo=True)[0]


if __name__ == "__main__":
    if sys.argv[1:] not in ([], ["--check"], ["--test"]):
        raise SystemExit("Usage: python3 desktop/prepare-sdk.py [--check | --test]")
    try:
        if sys.argv[1:] == ["--test"]:
            raise SystemExit(test())
        prepare(sys.argv[1:] == ["--check"])
    except (OSError, RuntimeError, subprocess.CalledProcessError) as error:
        raise SystemExit(str(error)) from error
