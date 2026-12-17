# Run as root on ai-server (stdin of `sudo python3 - <marker>...`): counts the 4 KiB blocks of the raw encrypted volume that still hold a marker: in the ext4 journal (inode 8, overwritten in turn, metadata such as file names only), in `*.bak*` DB copies (excluded like test.sh's file check), and anywhere else. Prints counts only.
import os
import subprocess
import sys

DEV = "/dev/mapper/open-webui"
CHUNK = 64 << 20


def blocks_with(markers):
    subprocess.run(["blockdev", "--flushbufs", DEV], check=True)
    fd = os.open(DEV, os.O_RDONLY)
    size, off, keep = os.lseek(fd, 0, os.SEEK_END), 0, max(map(len, markers)) - 1
    found = {m: set() for m in markers}
    prev = b""
    while off < size:
        chunk = os.pread(fd, CHUNK, off)
        if not chunk:
            break
        buf, base = (prev + chunk).lower(), off - len(prev)
        for m in markers:
            i = buf.find(m)
            while i != -1:
                found[m].add((base + i) // 4096)
                i = buf.find(m, i + 1)
        prev, off = chunk[-keep:], off + len(chunk)
    os.close(fd)
    return found


def debugfs(cmd):
    return subprocess.run(["debugfs", "-c", "-R", cmd, DEV], capture_output=True, text=True).stdout.split()


def kind(block):
    out = debugfs(f"icheck {block}")
    ino = out[-1] if out else "?"
    if ino == "8":
        return "journal"
    if ino.isdigit() and ".bak" in " ".join(debugfs(f"ncheck {ino}")):
        return "bak"
    return "other"


# a marker "hex:<bytes>" is searched as raw bytes (e.g. a slice of an image file)
args = {(bytes.fromhex(a[4:]) if a.startswith("hex:") else a.encode()).lower(): a[:20] for a in sys.argv[1:]}
for m, blocks in blocks_with(list(args)).items():
    kinds = [kind(b) for b in blocks]
    print(args[m], "other", kinds.count("other"), "journal", kinds.count("journal"), "bak", kinds.count("bak"))
