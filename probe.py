import os, struct, sys
tot = {}
for root in ("/usr/lib/x86_64-linux-gnu/wine", "/usr/lib/i386-linux-gnu/wine"):
    for d, _, files in os.walk(root):
        for f in files:
            p = os.path.join(d, f)
            try:
                with open(p, "rb") as fh:
                    b = fh.read(4096)
                    if b[:2] != b"MZ": continue
                    pe = struct.unpack_from("<I", b, 0x3c)[0]
                    fh.seek(pe)
                    h = fh.read(24)
                    if h[:4] != b"PE\0\0": continue
                    nsec = struct.unpack_from("<H", h, 6)[0]; opt = struct.unpack_from("<H", h, 20)[0]
                    fh.seek(pe + 24 + opt)
                    dbg = 0
                    for _ in range(nsec):
                        s = fh.read(40)
                        name = s[:8].rstrip(b"\0").decode("latin1")
                        raw = struct.unpack_from("<I", s, 16)[0]
                        if name.startswith("/") or name.startswith(".debug"): dbg += raw
                    key = (d.replace("/usr/lib/", ""),)
                    t = tot.setdefault(key, [0, 0, 0])
                    t[0] += 1; t[1] += os.path.getsize(p); t[2] += dbg
            except Exception as e:
                pass
for k, v in sorted(tot.items()):
    print("%-55s files=%5d size=%6d MB debug=%6d MB" % (k[0], v[0], v[1] >> 20, v[2] >> 20))
