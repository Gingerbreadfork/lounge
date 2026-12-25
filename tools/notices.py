#!/usr/bin/env python3
"""Writes the notices file a release carries: what the APK is built with that others wrote, each
with its licence, and the licence texts.

usage: tools/notices.py OUT

It reads what the build itself resolves: the crates the core and the plugins are built from, the
libraries on the app's release classpath with the licences their POMs name, which Gradle is asked
for through tools/notices.gradle, and the packages in the phone page's bundle. A licence text
that no package carries is kept in tools/notices. It stops with an error where it cannot say
what something's licence is, so run it after the APK is built.
"""

import glob
import hashlib
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
KEPT = os.path.join(ROOT, "tools", "notices")
ANDROID_TARGETS = ["aarch64-linux-android", "armv7-linux-androideabi"]
PLUGIN_TARGET = "wasm32-unknown-unknown"
# Workspace members that are tools for the desktop and are in no APK.
NOT_SHIPPED = {"lgp-tool", "uniffi-bindgen"}
LICENCE_FILE = re.compile(r"^(licen[sc]e|copying|notice|unlicense|copyright|al2\.0$|lgpl2\.1$|readme\.ijg$)", re.I)
# Folders of a crate that hold tests and tools, whose licences cover nothing that is built in.
NOT_BUILT_IN = re.compile(r"(^|/)(tests?|examples?|benches|fuzz|doc|docs|contrib|release|\.github)(/|$)", re.I)
# Libraries whose own files carry no licence text, and code inside a library that has its own.
KEPT_FOR = {"dev.rikka.shizuku": ["Shizuku-LICENSE.txt"], "net.java.dev.jna": ["libffi-LICENSE.txt"]}


def run(args, cwd):
    done = subprocess.run(args, cwd=cwd, capture_output=True, text=True)
    if done.returncode != 0:
        sys.exit(f"{' '.join(args)} failed in {cwd}:\n{done.stderr[-2000:]}")
    return done.stdout


def read(path):
    with open(path, encoding="utf-8", errors="replace") as file:
        return file.read()


class Texts:
    """Licence texts, each kept once and numbered in the order first seen."""

    def __init__(self):
        self.by_sum, self.order = {}, []

    def add(self, text):
        text = "\n".join(line.rstrip() for line in text.replace("\r\n", "\n").strip().split("\n"))
        key = hashlib.sha256(re.sub(r"\s+", " ", text).encode()).hexdigest()
        if key not in self.by_sum:
            self.by_sum[key] = len(self.order) + 1
            self.order.append(text)
        return self.by_sum[key]

    def of_folder(self, folder):
        """The numbers of the licence texts a package's folder holds."""
        found = []
        for path in sorted(glob.glob(os.path.join(folder, "**"), recursive=True)):
            inside = os.path.relpath(path, folder)
            if not os.path.isfile(path) or not LICENCE_FILE.match(os.path.basename(path)) or NOT_BUILT_IN.search(os.path.dirname(inside)):
                continue
            if inside.count("/") > 2 or "node_modules" in inside or os.path.getsize(path) > 200_000 or path.endswith((".rtf", ".rs", ".js", ".json")):
                continue
            number = self.add(read(path))
            if number not in found:
                found.append(number)
        return found

    def of_archive(self, data):
        """The numbers of the licence texts in a jar or an AAR, and in the jar inside an AAR."""
        found = []
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            for name in sorted(archive.namelist()):
                if name == "classes.jar":
                    found += [number for number in self.of_archive(archive.read(name)) if number not in found]
                elif not name.endswith("/") and name.startswith("META-INF/") and LICENCE_FILE.match(os.path.basename(name)):
                    number = self.add(archive.read(name).decode("utf-8", errors="replace"))
                    if number not in found:
                        found.append(number)
        return found


def crates(workspace, targets, texts, standard):
    """Every crate from elsewhere that what `workspace` ships for `targets` is built from."""
    found = {}
    for target in targets:
        meta = json.loads(run(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target], os.path.join(ROOT, workspace)))
        packages = {p["id"]: p for p in meta["packages"]}
        nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
        waiting = sorted(m for m in meta["workspace_members"] if packages[m]["name"] not in NOT_SHIPPED)
        seen = set(waiting)
        while waiting:
            for dep in nodes[waiting.pop()]["deps"]:
                # A crate used only to build or to test is not in the binary.
                if dep["pkg"] not in seen and any(kind["kind"] is None for kind in dep["dep_kinds"]):
                    seen.add(dep["pkg"])
                    waiting.append(dep["pkg"])
        for pkg in sorted(seen):
            p = packages[pkg]
            # A crate with no source named is one of Lounge's own, from a folder of this repository.
            if p.get("source") is None:
                continue
            licence = p.get("license") or "see its text"
            numbers = texts.of_folder(os.path.dirname(p["manifest_path"]))
            where = ""
            if not numbers and standard:
                # A crate that ships no text is used under a licence whose text is the same for all.
                offered = re.findall(r"[A-Za-z0-9.\-]+", licence.replace("/", " OR "))
                which = next((name for name in ("Apache-2.0", "MPL-2.0") if name in offered), None)
                if which is None:
                    sys.exit(f"{p['name']} {p['version']} ({licence}) carries no licence text; keep its text in tools/notices and name it here")
                numbers, where = [standard[which]], f", used under {which}"
            found[(p["name"], p["version"])] = (licence, p.get("repository") or "", numbers, where)
    return found


def android_libraries(texts):
    """The libraries on the app's release classpath, each with the licences its POM names and
    the licence texts its own files hold."""
    asked = ["./gradlew", "-q", "--console=plain", "--no-configuration-cache", "--init-script", os.path.join(ROOT, "tools", "notices.gradle"), ":app:libraryLicences"]
    cache = os.path.join(os.environ.get("GRADLE_USER_HOME", os.path.expanduser("~/.gradle")), "caches", "modules-2", "files-2.1")
    found = {}
    for line in run(asked, os.path.join(ROOT, "android")).splitlines():
        if not line.startswith("LIBRARY\t"):
            continue
        _, name, version, *licences = line.split("\t")
        group, artifact = name.split(":")
        numbers = []
        for path in sorted(glob.glob(os.path.join(cache, group, artifact, version, "*", f"{artifact}-{version}.*"))):
            if path.endswith((".aar", ".jar")) and not path.endswith("-sources.jar"):
                with open(path, "rb") as file:
                    numbers += [number for number in texts.of_archive(file.read()) if number not in numbers]
        numbers += [texts.add(read(os.path.join(KEPT, kept))) for kept in KEPT_FOR.get(group, [])]
        found[(name, version)] = ([tuple(licence.split("|", 1)) for licence in licences if licence], numbers)
    unnamed = [name for (name, _), (licences, _) in sorted(found.items()) if not licences]
    if not found or unnamed:
        sys.exit("Gradle named no licence for: " + (", ".join(unnamed) or "any library, since it listed none"))
    return found


def page_packages(texts):
    """The packages whose code is in the phone page's bundle, read from the bundle's source maps."""
    page = os.path.join(ROOT, "companion")
    found = {}
    with tempfile.TemporaryDirectory() as out:
        run(["pnpm", "exec", "vite", "build", "--sourcemap", "--outDir", out, "--emptyOutDir", "--logLevel", "error"], page)
        for path in sorted(glob.glob(os.path.join(out, "**", "*.map"), recursive=True)):
            for source in json.loads(read(path)).get("sources", []):
                # The last node_modules folder in the path is the package the file belongs to.
                at = source.rfind("node_modules/")
                if at < 0:
                    continue
                parts = source[at + len("node_modules/") :].split("/")
                name = "/".join(parts[:2]) if parts[0].startswith("@") else parts[0]
                folder = os.path.normpath(os.path.join(os.path.dirname(path), source[: at + len("node_modules/")], name))
                manifest = os.path.join(folder, "package.json")
                if not os.path.isfile(manifest):
                    sys.exit(f"the page's bundle holds {name}, and {manifest} is not there to say its licence")
                package = json.loads(read(manifest))
                numbers = texts.of_folder(os.path.realpath(folder))
                if not numbers:
                    sys.exit(f"{package['name']} {package['version']} is in the page's bundle and carries no licence text")
                found[(package["name"], package["version"])] = (package.get("license") or "see its text", numbers)
    if not found:
        sys.exit("the phone page's bundle names no package, which cannot be right: Svelte is in it")
    return found


def numbered(numbers):
    return "texts " + ", ".join(map(str, numbers)) if len(numbers) > 1 else f"text {numbers[0]}"


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    texts = Texts()
    # Lounge's own pictures, names and fonts from others come first, then the texts many share.
    own = {
        "fonts": [texts.add(read(path)) for path in sorted(glob.glob(os.path.join(ROOT, "design", "fonts", "OFL-*.txt")))],
        "symbols": [texts.add(read(os.path.join(ROOT, "plugins", "weather", "SYMBOLS-LICENSE")))],
        "countries": [texts.add(read(os.path.join(ROOT, "plugins", "radio", "COUNTRIES-LICENSE")))],
        "zones": [texts.add(read(os.path.join(ROOT, "plugins", "calendar", "ZONES-LICENSE")))],
    }
    # A first pass gathers the crates' texts, to find the one a crate with none is pointed to.
    crates("core", ANDROID_TARGETS, texts, {})
    apache = next((number for number, text in enumerate(texts.order, 1) if "Apache License" in text[:400] and "Version 2.0, January 2004" in text[:400] and "END OF TERMS AND CONDITIONS" in text), None)
    if apache is None:
        sys.exit("no crate carries the Apache License 2.0, which cannot be right")
    standard = {"Apache-2.0": apache, "MPL-2.0": texts.add(read(os.path.join(KEPT, "MPL-2.0.txt")))}
    core = crates("core", ANDROID_TARGETS, texts, standard)
    plugins = crates("plugins", [PLUGIN_TARGET], texts, standard)
    page = page_packages(texts)
    libraries = android_libraries(texts)
    rustc = run(["rustc", "--version"], os.path.join(ROOT, "core")).split()[1]

    out = [
        "Lounge: what it is built with",
        "",
        "Lounge itself is under the MIT licence; its text is in the file LICENSE of its source.",
        "The APK also holds the work of others, listed here with the licence each is under.",
        "The numbers point to the licence texts at the end of this file.",
        "",
        f"The fonts are under the SIL Open Font License ({numbered(own['fonts'])}). The Weather plugin's sky",
        f"symbols are Yr's, under the MIT licence ({numbered(own['symbols'])}). The Radio plugin's names of",
        f"countries are from the Unicode CLDR, under the Unicode License ({numbered(own['countries'])}), and so",
        f"are the Calendar plugin's names of Windows time zones ({numbered(own['zones'])}).",
        "",
        "Some of the crates below carry libraries written in C, which are built into the core:",
        "libjpeg-turbo in turbojpeg-sys, libwebp in libwebp-sys and SQLite, which is in the public",
        "domain, in libsqlite3-sys. This software is based in part on the work of the Independent",
        "JPEG Group.",
        "",
        f"The core and the plugins are built with Rust {rustc}, whose standard library is in them. It",
        "is under the MIT licence or the Apache License 2.0, with parts under the Unicode License;",
        f"its notices are at https://github.com/rust-lang/rust/blob/{rustc}/COPYRIGHT",
        "",
    ]

    def rust(title, found):
        out.extend([title, "=" * len(title), "", "Some of these are used while it is built and leave no code in it. The source of each is at", "the address under its name, which is where to find that of a crate under the Mozilla", "Public License.", ""])
        for (name, version), (licence, source, numbers, where) in sorted(found.items()):
            out.append(f"{name} {version}: {licence} ({numbered(numbers)}{where})" + (f"\n    {source}" if source else ""))
        out.append("")

    rust("Rust crates the core is built from", core)
    rust("Rust crates the plugins are built from", plugins)

    title = "Packages in the phone page"
    out.extend([title, "=" * len(title), ""])
    for (name, version), (licence, numbers) in sorted(page.items()):
        out.append(f"{name} {version}: {licence} ({numbered(numbers)})")
    out.append("")

    title = "Android libraries"
    out.extend([title, "=" * len(title), "", f"The Apache License 2.0 that most of these name is text {apache}. Where a library names two", "licences it offers a choice, and Lounge takes the Apache License 2.0.", ""])
    for (name, version), (licences, numbers) in sorted(libraries.items()):
        said = " or ".join(f"{licence} <{url}>" if url else licence for licence, url in licences)
        out.append(f"{name} {version}: {said}" + (f" ({numbered(numbers)})" if numbers else ""))
    out.append("")

    title = "Licence texts"
    out.extend([title, "=" * len(title)])
    for number, text in enumerate(texts.order, 1):
        out.extend(["", f"--- text {number} ---", "", text])
    out.append("")

    with open(sys.argv[1], "w", encoding="utf-8") as file:
        file.write("\n".join(out))
    print(f"{len(core)} crates in the core, {len(plugins)} in the plugins, {len(page)} packages in the page, {len(libraries)} Android libraries, {len(texts.order)} licence texts")


if __name__ == "__main__":
    main()
