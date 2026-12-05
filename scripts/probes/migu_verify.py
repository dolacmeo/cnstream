import os, pathlib, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
u = pathlib.Path(r"C:\Projects\cnstream\catalog\migu-sample-url.txt").read_text(encoding="utf-8").strip()
print("len", len(u))
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True,
                 headers={"User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36",
                          "Referer": "https://www.miguvideo.com/"})
try:
    with c.stream("GET", u) as r2:
        buf = b""
        for p in r2.iter_bytes(2048):
            buf += p
            if len(buf) >= 2048: break
    print("status", r2.status_code, "is_m3u8", b"#EXTM3U" in buf)
    print(buf[:120].decode("latin-1", "replace"))
except Exception as e:
    print("ERR", type(e).__name__)
