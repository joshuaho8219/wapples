# Temporary: what there is to build the assistant on, and how well it does on Windows.
import base64, glob, hashlib, io, json, os, re, subprocess, sys, tarfile, threading, time, urllib.parse, urllib.request, zipfile
def req(u, data=None, h={}, t=120): return urllib.request.urlopen(urllib.request.Request(u, data=data, headers={"User-Agent": "curl/8", **h}), timeout=t)
def api(p): return json.load(req("https://huggingface.co/api/" + p))
def say(*a): print(*a, flush=True)
def files(repo, show=True):
    try: d = api(f"models/{repo}?blobs=true")
    except Exception as e: say("  not there:", repo, e); return {}
    if show: say(f"== {repo} @ {d['sha']} license {(d.get('cardData') or {}).get('license')}")
    out = {}
    for s in d["siblings"]:
        h = (s.get("lfs") or {}).get("sha256", ""); out[s["rfilename"]] = (s.get("size"), h)
        if show and len(out) < 60 and not s["rfilename"].endswith((".wav", ".md")): say("  ", s.get("size"), h, s["rfilename"])
    return out
def find(q):
    r = api("models?search=" + urllib.parse.quote(q) + "&limit=30"); say(f"-- {q}:", ", ".join(m["id"] for m in r)); return [m["id"] for m in r]
def fetch(u, to):
    os.makedirs(os.path.dirname(to) or ".", exist_ok=True); s, n, t = hashlib.sha256(), 0, time.time()
    with req(u) as r, open(to, "wb") as f:
        while b := r.read(1 << 20): f.write(b); s.update(b); n += len(b)
    say(f"fetched {u} {n} {s.hexdigest()} in {time.time()-t:.0f} s"); return to
def builds():
    t = subprocess.run(["git", "ls-remote", "--tags", "--refs", "https://github.com/ggml-org/llama.cpp"], capture_output=True, text=True).stdout
    b = sorted({int(m) for m in re.findall(r"refs/tags/b(\d+)$", t, re.M)}); say("engine: newest builds", b[-4:], "others", [x for x in re.findall(r"refs/tags/(\S+)", t) if not re.fullmatch(r"b\d+", x)][-6:]); return b
def engine(kind="vulkan"):
    for n in reversed(builds()[-6:]):
        u = f"https://github.com/ggml-org/llama.cpp/releases/download/b{n}/llama-b{n}-bin-win-{kind}-x64.zip"
        try: p = fetch(u, "dl/engine.zip")
        except Exception as e: say(u, e); continue
        z = zipfile.ZipFile(p); z.extractall("engine"); say([(i.filename, i.file_size) for i in z.infolist() if "server" in i.filename or i.filename.endswith(".dll")])
        return glob.glob("engine/**/llama-server.exe", recursive=True)[0]
def hf(repo, name): return f"https://huggingface.co/{repo}/resolve/main/{name}"
class Server:
    def __init__(s, exe, *args, port=18100):
        s.port = port; s.t = time.time(); s.log = open(f"server-{port}.log", "wb")
        s.p = subprocess.Popen([exe, "--host", "127.0.0.1", "--port", str(port), "--no-webui", *args], stdout=s.log, stderr=s.log, env={**os.environ, "LLAMA_API_KEY": "k"})
        while time.time() - s.t < 180:
            if s.p.poll() is not None: break
            try:
                if req(f"http://127.0.0.1:{port}/health", t=2).status == 200: say(f"   ready after {time.time()-s.t:.1f} s"); return
            except Exception: time.sleep(0.2)
        say("   did not start"); s.tail()
    def tail(s, n=30): s.log.flush(); say(open(f"server-{s.port}.log", errors="replace").read()[-n*120:])
    def post(s, path, data, kind="application/json"):
        t = time.time()
        try: r = req(f"http://127.0.0.1:{s.port}{path}", data if isinstance(data, bytes) else json.dumps(data).encode(), {"Authorization": "Bearer k", "Content-Type": kind}, 300).read()
        except urllib.error.HTTPError as e: r = e.read(); say("   refused:", path, e, r[:300])
        return time.time() - t, r
    def memory(s):
        o = subprocess.run(["powershell", "-NoProfile", "-Command", f"(Get-Process -Id {s.p.pid}).PeakWorkingSet64/1MB"], capture_output=True, text=True).stdout.strip(); return o
    def hear(s, wav):
        b = "xxBOUNDxx"; body = b"".join([f'--{b}\r\nContent-Disposition: form-data; name="model"\r\n\r\nx\r\n'.encode(), f'--{b}\r\nContent-Disposition: form-data; name="response_format"\r\n\r\njson\r\n'.encode(),
            f'--{b}\r\nContent-Disposition: form-data; name="file"; filename="a.wav"\r\nContent-Type: audio/wav\r\n\r\n'.encode(), open(wav, "rb").read(), f"\r\n--{b}--\r\n".encode()])
        return s.post("/v1/audio/transcriptions", body, "multipart/form-data; boundary=" + b)
    def end(s): s.p.kill(); s.p.wait()
def speak(lines):  # (name, voice, rate, text) with Windows' own voices, as 16 kHz mono
    ps = "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.GetInstalledVoices() | ForEach-Object { 'voice ' + $_.VoiceInfo.Name + ' ' + $_.VoiceInfo.Culture }; $f = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono);\n"
    for n, v, r, t in lines: ps += f"$s.SelectVoice('{v}'); $s.Rate = {r}; $s.SetOutputToWaveFile('wav\\{n}.wav', $f); $s.Speak('{t}'); $s.SetOutputToNull()\n"
    os.makedirs("wav", exist_ok=True); open("speak.ps1", "w", encoding="utf-8-sig").write(ps)
    say(subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "speak.ps1"], capture_output=True, text=True).stdout)
def seconds(w): return (os.path.getsize(w) - 44) / 32000
what = sys.argv[1]

def github(tag, repo="ggml-org/llama.cpp"):
    try: d = json.load(req(f"https://api.github.com/repos/{repo}/releases/tags/{tag}"))
    except Exception as e: say("  ", repo, tag, e); return []
    say(f"== {repo} {tag} prerelease {d.get('prerelease')} {d.get('published_at')}"); return [(a["name"], a["size"], a.get("digest"), a["browser_download_url"]) for a in d["assets"]]
if what == "voice":
    for t in ("v1.3.0", "v1.2.0"):
        for a in github(t):
            if "win" in a[0]: say("  ", a[:3])
    exe = engine(); R = "ggml-org/Kokoro-82M-GGUF"
    a, b = fetch(hf(R, "Kokoro-82M-F32.gguf"), "dl/k.gguf"), fetch(hf(R, "mmproj-Kokoro-82M-F16.gguf"), "dl/k-mm.gguf")
    s = Server(exe, "-m", a, "--mmproj", b, "-np", "1", port=18101)
    T = ["Dark mode is on.", "The capital of Australia is Canberra. About four hundred and seventy thousand people live there.", "I have set a timer for twelve minutes, and the music is playing.", "Qwen is running on your PC, and nothing that you say leaves it."]
    for v in ("af_heart", "am_michael", "bf_emma"):
        for t in T[: 4 if v == "af_heart" else 1]:
            d, r = s.post("/v1/audio/speech", {"input": t, "voice": v, "response_format": "wav", "model": "k"}); open("out.wav", "wb").write(r); say(f"   {v}: {len(t)} letters in {d:.2f} s, {len(r)} bytes, head {r[:44].hex()}")
    d, r = s.post("/v1/audio/speech", {"input": T[1], "voice": "af_heart", "response_format": "wav"}); open("out.wav", "wb").write(r); say("   memory MB", s.memory()); d, r = s.post("/props", {}) ; s.end()
    R = "ggml-org/Qwen3-ASR-0.6B-GGUF"; q = Server(exe, "-m", fetch(hf(R, "Qwen3-ASR-0.6B-Q8_0.gguf"), "dl/asr.gguf"), "--mmproj", fetch(hf(R, "mmproj-Qwen3-ASR-0.6B-Q8_0.gguf"), "dl/asr-mm.gguf"), "-c", "2048", "-np", "1", "-ub", "256", "-b", "1024", port=18102)
    d, r = q.hear("out.wav"); say(f"   heard of it in {d:.2f} s:", r.decode()[:300]); say("   memory MB", q.memory()); q.end()
if what == "chat":
    exe = engine(); R = "unsloth/Qwen3.5-2B-GGUF"; have = files(R, False); n = [x for x in have if x.endswith("Q4_K_M.gguf")][0]; say(n, have[n]); m = fetch(hf(R, n), "dl/m.gguf")
    os.makedirs("slots", exist_ok=True); s = Server(exe, "-m", m, "-c", "8192", "-np", "1", "--slot-save-path", os.path.abspath("slots") + os.sep, "--offline", port=18103)
    body = json.load(open("tests/request.json", encoding="utf-8"))
    def ask(q):
        body["messages"][-1]["content"] = q; body["stream"] = False; d, r = s.post("/v1/chat/completions", body); j = json.loads(r); c = j.get("choices", [{}])[0].get("message", {}); say(f"   {d:.2f} s  {q} -> {c.get('content')!r} {[t['function'] for t in c.get('tool_calls') or []]} {j.get('timings', {}).get('cache_n')} cached, {j.get('timings', {}).get('predicted_per_second')}/s")
    ask("turn on dark mode"); ask("what is the capital of Australia?"); ask("open spotify")
    d, r = s.post("/slots/0?action=save", {"filename": "warm.bin"}); say(f"   saved in {d:.2f} s", r[:300]); say("   memory MB", s.memory()); s.end(); say("   on disk", [(f, os.path.getsize("slots/" + f)) for f in os.listdir("slots")])
    s = Server(exe, "-m", m, "-c", "8192", "-np", "1", "--slot-save-path", os.path.abspath("slots") + os.sep, "--offline", port=18104)
    d, r = s.post("/slots/0?action=restore", {"filename": "warm.bin"}); say(f"   restored in {d:.2f} s", r[:300]); ask("mute the sound"); ask("how far away is the moon?"); s.end()
    bad = subprocess.run(["curl.exe", "-s", "-o", "NUL", "-w", "%{http_code}", "http://127.0.0.1:18104/v1/models"], capture_output=True, text=True).stdout; say("   after the end", bad)
if what == "wake":
    say(subprocess.run([sys.executable, "-m", "pip", "install", "-q", "sherpa-onnx", "sentencepiece", "numpy"], capture_output=True, text=True).stderr[-500:])
    import sherpa_onnx, sentencepiece, numpy as np, wave
    for a in github("kws-models", "k2-fsa/sherpa-onnx"): say("  ", a[:3])
    D, Z = "Microsoft David Desktop", "Microsoft Zira Desktop"; V = [(D, r) for r in (-3, 0, 3)] + [(Z, r) for r in (-3, 0, 3)]
    yes = ["Hey Qwen", "Hey Quen", "Hey Kwen", "Hey Quen, what time is it?", "Hey Kwen, turn on dark mode.", "Hey, Quen!"]
    no = ["Hey, when is the meeting?", "Hey Gwen, how are you?", "The queen went to the market, and then she came home.", "They went in the afternoon.", "Hey, can we go now?", "I would like a frequent flyer card.", "Hey Siri, what time is it?", "Hey Quentin, come here.",
          "The quick brown fox jumps over the lazy dog, while the rain keeps falling on the old town and nobody seems to mind it.", "He questioned whether the quest was worth it.", "Hey, quit it!", "Say when.", "They quenched their thirst."]
    L = [(f"y{i}-{j}", v, r, t) for i, t in enumerate(yes) for j, (v, r) in enumerate(V)] + [(f"n{i}-{j}", v, r, t) for i, t in enumerate(no) for j, (v, r) in enumerate(V)]; speak(L)
    def load(path):
        with wave.open(path) as w: return np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16).astype(np.float32) / 32768
    for M in ("sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01", "sherpa-onnx-kws-zipformer-zh-en-3M-2025-12-20"):
        p = fetch(f"https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/{M}.tar.bz2", f"dl/{M}.tar.bz2"); tarfile.open(p).extractall("kws"); d = f"kws/{M}"
        say("  ", [(n, os.path.getsize(f"{d}/{n}")) for n in os.listdir(d) if os.path.isfile(f"{d}/{n}")])
        def pick(k): return f"{d}/" + sorted((n for n in os.listdir(d) if n.startswith(k) and n.endswith(".onnx")), key=lambda n: ("int8" not in n, "chunk-16" not in n, n))[0]
        known = {l.split()[0] for l in open(f"{d}/tokens.txt", encoding="utf-8") if l.strip()}
        if "gigaspeech" in M:
            sp = sentencepiece.SentencePieceProcessor(); sp.load(f"{d}/bpe.model"); t = lambda w: sp.encode(w, out_type=str)
            sets = {"two": ["HEY QUEN", "HEY KWEN"], "more": ["HEY QUEN", "HEY KWEN", "HEY CUEN", "HEY QUIN", "HEY QUINN", "HEY CWEN"], "wide": ["HEY QUEN", "HEY KWEN", "HEY CUEN", "HEY QUIN", "HEY QUINN", "HEY CWEN", "HEY GWEN", "HEY WHEN", "HEY QUEEN"]}
        else:
            say("   tokens:", sorted(known)[:400]); t = lambda w: w.split()
            sets = {"one": ["HH EY1 K W EH1 N"], "two": ["HH EY1 K W EH1 N", "HH EY1 K W IH1 N"], "more": ["HH EY1 K W EH1 N", "HH EY1 K W IH1 N", "HH EY1 K Y UW1 W EH1 N", "HH EY1 CH W EH1 N"]}
        for name, set_ in sets.items():
            for thr, score in ((0.35, 1.0), (0.25, 1.0), (0.15, 1.5), (0.1, 2.0)):
                lines = [" ".join(t(w)) + " @" + w.replace(" ", "_") for w in set_ if all(x in known for x in t(w))]
                if not lines: say("   no tokens for", set_, [t(w) for w in set_]); continue
                open("kw.txt", "w", encoding="utf-8").write("\n".join(lines))
                k = sherpa_onnx.KeywordSpotter(tokens=f"{d}/tokens.txt", encoder=pick("encoder"), decoder=pick("decoder"), joiner=pick("joiner"), num_threads=1, keywords_file="kw.txt", keywords_score=score, keywords_threshold=thr, provider="cpu")
                hit, false, cpu, dur, late = 0, [], 0.0, 0.0, []
                for n, v, r, q in L:
                    x = np.concatenate([np.zeros(8000, np.float32), load(f"wav/{n}.wav"), np.zeros(12800, np.float32)]); st = k.create_stream(); t0 = time.process_time(); got = ""
                    for c in range(0, len(x), 1600):
                        st.accept_waveform(16000, x[c:c+1600])
                        while k.is_ready(st):
                            k.decode_stream(st); g = k.get_result(st)
                            if g: got or late.append(c / 16000 - 0.5); got = got or g; k.reset_stream(st)
                    cpu += time.process_time() - t0; dur += len(x) / 16000
                    if n[0] == "y": hit += bool(got)
                    elif got: false.append((q[:30], got))
                say(f"   {name} {lines if thr == 0.35 else ''} threshold {thr} score {score}: {hit}/{len(yes)*len(V)} heard, {len(false)}/{len(no)*len(V)} wrong {sorted(set(false))[:9]}, {cpu/dur*100:.1f}% of a core")
