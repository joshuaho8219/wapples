# Temporary: what there is for a model to see with.
import json, urllib.request
def api(p): return json.load(urllib.request.urlopen(urllib.request.Request("https://huggingface.co/api/" + p, headers={"User-Agent": "curl/8"}), timeout=60))
for n in "0.8B", "2B", "4B", "9B":
    d = api(f"models/unsloth/Qwen3.5-{n}-GGUF?blobs=true"); print("==", n, d["sha"], (d.get("cardData") or {}).get("license"))
    for s in d["siblings"]:
        if "mmproj" in s["rfilename"] or "Q4_K_M" in s["rfilename"]: print("  ", s["rfilename"], s["size"], (s.get("lfs") or {}).get("sha256"))
