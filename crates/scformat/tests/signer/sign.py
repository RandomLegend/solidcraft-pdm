"""Sign a SolidCraft design container as SolidCraft 0.51 does (docs/formats/cose-provenance.md).

    sign.py ed25519 KEYSEED_HEX IN OUT [author]
    sign.py openpgp GNUPGHOME IN OUT [author]

Appends a record to `provenance/log.cbor` (keeping earlier records, linked by `prev`/`oldest`).
Test fixtures only: SolidCraft's command line can't sign, its desktop app signs on Save.
"""
import hashlib, io, os, struct, subprocess, sys, tempfile, time, zipfile

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives import serialization

ENTRY = "provenance/log.cbor"
CONTENT_TYPE = "application/vnd.solidcraft.provenance-manifest+cbor"


# --- minimal CBOR (RFC 8949) -------------------------------------------------------------
class Tag:
    def __init__(self, tag, value):
        self.tag, self.value = tag, value


def head(major, n):
    if n < 24:
        return bytes([major << 5 | n])
    for ai, fmt in ((24, ">B"), (25, ">H"), (26, ">I"), (27, ">Q")):
        if n < 1 << (8 * struct.calcsize(fmt)):
            return bytes([major << 5 | ai]) + struct.pack(fmt, n)
    raise ValueError(n)


def enc(v):
    if isinstance(v, Tag):
        return head(6, v.tag) + enc(v.value)
    if isinstance(v, bool):
        return b"\xf5" if v else b"\xf4"
    if isinstance(v, int):
        return head(0, v) if v >= 0 else head(1, -1 - v)
    if isinstance(v, (bytes, bytearray)):
        return head(2, len(v)) + bytes(v)
    if isinstance(v, str):
        b = v.encode()
        return head(3, len(b)) + b
    if isinstance(v, list):
        return head(4, len(v)) + b"".join(enc(x) for x in v)
    if isinstance(v, dict):
        return head(5, len(v)) + b"".join(enc(k) + enc(x) for k, x in v.items())
    raise TypeError(type(v))


def dec(b, i=0):
    ib = b[i]; major, ai = ib >> 5, ib & 31; i += 1
    if ai < 24: n = ai
    else:
        size = {24: 1, 25: 2, 26: 4, 27: 8}[ai]
        n = int.from_bytes(b[i:i + size], "big"); i += size
    if major == 0: return n, i
    if major == 1: return -1 - n, i
    if major == 2: return b[i:i + n], i + n
    if major == 3: return b[i:i + n].decode(), i + n
    if major == 4:
        out = []
        for _ in range(n):
            x, i = dec(b, i); out.append(x)
        return out, i
    if major == 5:
        out = {}
        for _ in range(n):
            k, i = dec(b, i); x, i = dec(b, i); out[k] = x
        return out, i
    if major == 6:
        x, i = dec(b, i); return Tag(n, x), i
    raise ValueError(major)


# --- signing --------------------------------------------------------------------------------
def authoritative(name):
    return name not in ("document.json", "container.json") and not name.startswith("cache/") and not name.startswith("provenance/")


def main():
    method, key, src, dst = sys.argv[1:5]
    author = sys.argv[5] if len(sys.argv) > 5 else None
    with zipfile.ZipFile(src) as z:
        entries = [(info, z.read(info.filename)) for info in z.infolist()]
    data = {i.filename: d for i, d in entries}
    previous = []
    if ENTRY in data:
        previous = dec(data[ENTRY])[0]["records"]
    doc = data["document.json"]
    import json
    fmt = json.loads(doc).get("format", "")
    manifest = {
        "v": 1,
        "document": hashlib.sha256(doc).digest(),
        "container": hashlib.sha256(data["container.json"]).digest(),
        "parts": [{"name": n, "len": len(d), "sha256": hashlib.sha256(d).digest()} for n, d in sorted(data.items()) if authoritative(n)],
        "format": fmt,
        "pending": [],
    }
    if previous:
        manifest["prev"] = hashlib.sha256(previous[-1]).digest()
        manifest["oldest"] = hashlib.sha256(previous[0]).digest()
    manifest["created"] = int(time.time())
    manifest["app"] = "0.51.2"
    if author:
        manifest["author"] = author
    manifest["tool"] = "desktop"
    if method == "ed25519":
        sk = Ed25519PrivateKey.from_private_bytes(bytes.fromhex(key))
        pk = sk.public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)
        manifest["public_key"] = pk
        payload = enc(manifest)
        protected = enc({1: -8, 3: CONTENT_TYPE, 4: hashlib.sha256(pk).digest()})
        tbs = enc(["Signature1", protected, b"", payload])
        record = enc(Tag(18, [protected, {}, payload, sk.sign(tbs)]))
    else:
        payload = enc(manifest)
        env = dict(os.environ, GNUPGHOME=key)
        with tempfile.TemporaryDirectory() as t:
            m = os.path.join(t, "m")
            open(m, "wb").write(payload)
            subprocess.run(["gpg", "--batch", "--yes", "--detach-sign", "-o", m + ".sig", m], env=env, check=True, capture_output=True)
            sig = open(m + ".sig", "rb").read()
        pub = subprocess.run(["gpg", "--batch", "--export"], env=env, check=True, capture_output=True).stdout
        record = enc({"v": 1, "kind": "openpgp", "manifest": payload, "signature": sig, "key": pub})
    envelope = enc({"v": 1, "kind": "solidcraft-provenance", "records": previous + [record]})
    with zipfile.ZipFile(dst, "w") as out:
        for info, d in entries:
            if info.filename == ENTRY:
                continue
            out.writestr(info, d)
        out.writestr(zipfile.ZipInfo(ENTRY, date_time=(1980, 1, 1, 0, 0, 0)), envelope, compress_type=zipfile.ZIP_DEFLATED)


if __name__ == "__main__":
    main()
