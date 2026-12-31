#!/usr/bin/env python3
"""Fails when the core library in an APK makes a system call that is not on the list below.

Android ends an app that makes a call its version does not allow, and an older Android allows
fewer. The linker cannot see the number passed to libc's `syscall`, so a library can pick up a
newer call with a dependency update and run everywhere but on an old TV. The app's build runs
this on the release APK, and it can be run on any by hand:

    tools/native_syscalls.py android/app/build/outputs/apk/debug/app-debug.apk

Before adding a number, find it in bionic's SYSCALLS.TXT and its seccomp lists as they were for
Android 9, the oldest Lounge runs on.
"""
import collections
import glob
import os
import re
import struct
import subprocess
import sys
import tempfile
import zipfile

LIBRARY = "liblounge_core.so"
ALLOWED = {
    "armeabi-v7a": {224: "gettid", 240: "futex", 366: "accept4", 384: "getrandom"},
    "arm64-v8a": {98: "futex", 178: "gettid", 242: "accept4", 270: "process_vm_readv", 278: "getrandom"},
}
# How many instructions back from a call the number is looked for.
REACH = 16
# The moves that put a whole constant in a register whatever the flags say.
MOVES = ("mov", "movs", "movw", "mov.w", "movs.w")
# Instructions whose first operand is not a register they write.
READS = ("st", "cmp", "cmn", "tst", "teq", "push", "cb", "tb", "it", "nop", "vst", "ccmp")
# Instructions that can write a register that is not their first operand.
LOADS = ("ldm", "ldp", "ldrd", "ldxp", "ldaxp", "umull", "smull", "umlal", "smlal")
# The helper the linker adds for a jump from Thumb code to a stub.
THUNK = ("movw", "movt", "add", "bx")


def objdump():
    roots = [os.environ.get("ANDROID_NDK_HOME")]
    sdk = os.environ.get("ANDROID_HOME") or os.path.expanduser("~/Android/Sdk")
    roots += sorted(glob.glob(os.path.join(sdk, "ndk", "*")), reverse=True)
    for root in filter(None, roots):
        tools = glob.glob(os.path.join(root, "toolchains", "llvm", "prebuilt", "*", "bin", "llvm-objdump"))
        if tools:
            return tools[0]
    return None


def instructions(listing):
    """Each instruction in a disassembly as (address, name, operands), without the disassembler's notes."""
    with open(listing, encoding="utf-8", errors="replace") as lines:
        for line in lines:
            parts = line.rstrip("\n").split("\t")
            if len(parts) < 2 or not line.startswith(" "):
                continue
            operands = re.split(r"\s+(?://|@)", parts[2])[0].strip() if len(parts) > 2 else ""
            yield parts[0].strip().rstrip(":"), parts[1], operands


def arm_stub(path):
    """The address of the stub that 32-bit code calls for libc's `syscall`, or None if it has none."""
    data = open(path, "rb").read()
    shoff, = struct.unpack_from("<I", data, 0x20)
    shentsize, shnum, shstrndx = struct.unpack_from("<HHH", data, 0x2E)
    heads = [struct.unpack_from("<10I", data, shoff + i * shentsize) for i in range(shnum)]
    names = heads[shstrndx][4]
    sections = {data[names + h[0]:data.index(b"\0", names + h[0])].decode(): h for h in heads}
    relocations, plt = sections[".rel.plt"], sections[".plt"]
    symbols, strings = heads[relocations[6]], heads[heads[relocations[6]][6]]
    slot = None
    for at in range(relocations[4], relocations[4] + relocations[5], 8):
        offset, info = struct.unpack_from("<II", data, at)
        name_at = strings[4] + struct.unpack_from("<I", data, symbols[4] + (info >> 8) * 16)[0]
        if data[name_at:data.index(b"\0", name_at)] == b"syscall":
            slot = offset
    if slot is None:
        return None

    def rotated(word):
        turn = 2 * ((word >> 8) & 0xF)
        return ((word & 0xFF) >> turn | (word & 0xFF) << (32 - turn)) & 0xFFFFFFFF

    # Each stub adds up the address of the slot it jumps through: add ip, pc; add ip, ip; ldr pc, [ip]!
    for at in range(plt[4], plt[4] + plt[5] - 8, 4):
        a, b, c = struct.unpack_from("<3I", data, at)
        if a >> 12 == 0xE28FC and b >> 12 == 0xE28CC and c >> 12 == 0xE5BCF:
            address = plt[3] + at - plt[4]
            if (address + 8 + rotated(a) + rotated(b) + (c & 0xFFF)) & 0xFFFFFFFF == slot:
                return address
    sys.exit(f"{path}: the stub for syscall was not found; this check needs teaching the library's new layout")


def arm_padding(path):
    """
    The addresses of the no-ops that pad ARM code after a jump. Read as Thumb, each is a call to
    wherever its address happens to point, which can be the stub.
    """
    data = open(path, "rb").read()
    shoff, = struct.unpack_from("<I", data, 0x20)
    shentsize, shnum, shstrndx = struct.unpack_from("<HHH", data, 0x2E)
    heads = [struct.unpack_from("<10I", data, shoff + i * shentsize) for i in range(shnum)]
    names = heads[shstrndx][4]
    text = next(h for h in heads if data[names + h[0]:data.index(b"\0", names + h[0])] == b".text")
    start = text[4] + (-text[3] % 4)
    words = [word for word, in struct.iter_unpack("<I", data[start:start + (text[4] + text[5] - start) // 4 * 4])]
    nop, padding = 0xE320F000, set()
    for i in range(1, len(words)):
        if words[i] == nop and (words[i - 1] >> 24 == 0xEA or text[3] + start - text[4] + (i - 1) * 4 in padding):
            padding.add(text[3] + start - text[4] + i * 4)
    return padding


def jumps(listing, stub):
    """Every address the code jumps to, and the addresses of the helpers that jump on to [stub]."""
    landings, thunks, last = set(), [], collections.deque(maxlen=4)
    for instruction in instructions(listing):
        _, name, operands = instruction
        if name.startswith(("b", "cb", "tb")):
            target = operands.split(", ")[-1].split(" ")[0]
            if target.startswith("0x"):
                landings.add(int(target, 16))
        last.append(instruction)
        if stub is None or tuple(name for _, name, _ in last) != THUNK or any(not o.startswith("r12") for _, _, o in last):
            continue
        low, high = (int(o.split("#")[1], 0) for _, _, o in list(last)[:2])
        if (int(last[2][0], 16) + 4 + (high << 16 | low)) & 0xFFFFFFFF == stub:
            thunks.append(int(last[0][0], 16))
    return landings, thunks


def number_before(call, before, register, landings, condition=""):
    """
    The constant put in [register] by the instructions [before] the one at [call], or None when
    it cannot be read off. A call made only on [condition] also takes a move made on the same one.
    """
    moves = MOVES + ((f"mov{condition}", f"mov{condition}.w", f"movw{condition}") if condition else ())
    # A jump that lands between the move and the call brings a number of its own.
    landed = int(call, 16) in landings
    for address, name, operands in reversed(before):
        if landed or name.startswith("b") and not name.startswith("bic") or name in ("ret", "pop"):
            return None
        if name.startswith(LOADS) and re.search(rf"\b({'|'.join(register)})\b", operands):
            return None
        # A comparison between the move and the call may have changed what the condition means.
        if condition and name.startswith(("cmp", "cmn", "tst", "teq")):
            return None
        if operands.split(",")[0].strip() in register and not name.startswith(READS):
            found = re.search(r"#(0x[0-9a-f]+|\d+)$", operands)
            return int(found.group(1), 0) if found and name in moves else None
        landed = int(address, 16) in landings
    return None


def calls(tool, path, abi, tmp):
    """Every call or jump to libc's `syscall` in the library, as (address, number or None)."""
    listing = os.path.join(tmp, abi + ".s")
    thumb = ["--triple=thumbv7-linux-androideabi"] if abi == "armeabi-v7a" else []
    with open(listing, "wb") as out:
        subprocess.run([tool, "-d", "--no-show-raw-insn", *thumb, path], stdout=out, check=True)
    stub = arm_stub(path) if thumb else None
    padding = arm_padding(path) if thumb else set()
    landings, thunks = jumps(listing, stub)
    if thumb:
        # Data between Thumb functions reads as jumps to anywhere, so where jumps land is only known for 64-bit code.
        landings = set()
        targets = [] if stub is None else [f"{address:#x}" for address in [stub, *thunks]]
        # Only long jumps count: the ARM code in the library reads as short Thumb jumps, some of
        # them to a helper. A target is printed with the nearest symbol after it.
        aimed = lambda name, operands: (name in ("bl", "blx") or name.startswith("b") and name.endswith(".w")) and operands.split(" ")[0] in targets
        # What a jump is conditional on, as in beq.w.
        condition = lambda name: "" if name in ("bl", "blx") else name[1:-2]
        register = ("r0",)
    else:
        aimed = lambda name, operands: operands.endswith("<syscall@plt>")
        # A conditional jump here reads as a number that could not be read.
        condition = lambda name: ""
        register = ("w0", "x0")
    found, raw, before = [], [], collections.deque(maxlen=REACH)
    for address, name, operands in instructions(listing):
        if aimed(name, operands) and int(address, 16) not in padding:
            found.append((address, number_before(address, before, register, landings, condition(name))))
        if name == "svc":
            raw.append(address)
        before.append((address, name, operands))
    # Thumb disassembly reads the data between functions as instructions, so only 64-bit code can be asked.
    if raw and not thumb:
        sys.exit(f"{abi}: system calls made without libc at {', '.join(raw[:5])}; this check cannot read their numbers")
    return found


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    tool = objdump()
    if tool is None:
        # A build machine always has the NDK, so there the check must not be skipped.
        if os.environ.get("CI"):
            sys.exit("system calls not checked: no llvm-objdump in the Android NDK")
        print("system calls not checked: no llvm-objdump in the Android NDK")
        return
    problems = []
    with tempfile.TemporaryDirectory() as tmp, zipfile.ZipFile(sys.argv[1]) as apk:
        for abi, allowed in ALLOWED.items():
            name = f"lib/{abi}/{LIBRARY}"
            if name not in apk.namelist():
                continue
            found = calls(tool, apk.extract(name, tmp), abi, tmp)
            if not found:
                problems.append(f"{abi}: no call to syscall was found, so this check has stopped working")
            unread = [address for address, number in found if number is None]
            if unread:
                problems.append(f"{abi}: the number could not be read at {', '.join(unread[:5])}")
            new = sorted({number for _, number in found if number is not None and number not in allowed})
            if new:
                problems.append(f"{abi}: system calls not on the list: {', '.join(map(str, new))}")
            used = sorted({number for _, number in found if number in allowed})
            print(f"{abi}: {len(found)} calls: {', '.join(f'{allowed[n]} ({n})' for n in used)}")
    if problems:
        sys.exit("\n".join(problems) + "\nAn Android that does not allow a call ends the app; see the top of tools/native_syscalls.py")


if __name__ == "__main__":
    main()
