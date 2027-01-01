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
if what == "list":
    builds()
    for q in "Qwen3-ASR GGUF", "Kokoro GGUF", "Kokoro-82M-GGUF", "Qwen3-TTS GGUF", "pocket-tts GGUF", "sherpa-onnx-kws", "sherpa-onnx-qwen3-asr": find(q)
    for r in ("ggml-org/Qwen3-ASR-0.6B-GGUF", "ggml-org/Kokoro-82M-GGUF", "ggml-org/Qwen3-TTS-12Hz-0.6B-Base-GGUF", "ggml-org/Qwen3-TTS-12Hz-0.6B-CustomVoice-GGUF", "ggml-org/Qwen3-TTS-12Hz-1.7B-Base-GGUF", "ggml-org/pocket-tts-GGUF",
              "csukuangfj/sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01", "csukuangfj2/sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01"): files(r)
if what == "ears":
    exe = engine(); say(subprocess.run([exe, "--version"], capture_output=True, text=True).stderr[:600])
    R = "ggml-org/Qwen3-ASR-0.6B-GGUF"; have = files(R)
    main = sorted((n for n in have if n.endswith(".gguf") and "mmproj" not in n.lower()), key=lambda n: ("q8" not in n.lower(), have[n][0]))[0]
    proj = sorted((n for n in have if n.endswith(".gguf") and "mmproj" in n.lower()), key=lambda n: ("q8" not in n.lower(), have[n][0]))[0]
    a, b = fetch(hf(R, main), "dl/asr.gguf"), fetch(hf(R, proj), "dl/asr-mm.gguf")
    D, Z = "Microsoft David Desktop", "Microsoft Zira Desktop"
    L = [("short", Z, 0, "Turn on dark mode."), ("timer", D, 0, "Set a timer for twelve minutes, and play some music."), ("question", Z, 1, "What is the capital of Australia, and how many people live there?"),
         ("long", D, 0, "Dear Anna, thank you for your letter. I am afraid that I will not be able to come on Friday, because my train only arrives late in the evening. Could we meet on Saturday morning instead? I would bring breakfast. Best wishes, Tom."),
         ("hey1", Z, 0, "Hey Qwen"), ("hey2", D, 0, "Hey Qwen"), ("hey3", Z, 0, "Hey Quen, what time is it?"), ("hey4", D, -2, "Hey Kwen, open the calculator.")]
    speak(L)
    s = Server(exe, "-m", a, "--mmproj", b, "-c", "4096", "-np", "1")
    for n, *_ , t in L:
        for k in range(2 if n in ("short", "long") else 1):
            d, r = s.hear(f"wav/{n}.wav"); say(f"   {n}: {seconds(f'wav/{n}.wav'):.1f} s of speech in {d:.2f} s: {r.decode(errors='replace')[:400]}")
    say("   memory MB", s.memory()); s.end()
if what == "wake":
    say(subprocess.run([sys.executable, "-m", "pip", "install", "-q", "sherpa-onnx", "sentencepiece", "numpy"], capture_output=True, text=True).stderr[-500:])
    import sherpa_onnx, sentencepiece, numpy as np, wave
    R = "csukuangfj/sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01"; have = files(R)
    for n in have:
        if n.endswith((".onnx", ".txt", ".model")): fetch(hf(R, n), "kws/" + n)
    sp = sentencepiece.SentencePieceProcessor(); sp.load("kws/bpe.model")
    ways = ["HEY QUEN", "HEY KWEN", "HEY CUEN", "HEY GWEN", "HEY QUINN", "HEY WHEN", "HEY QUEEN", "HEY CHWEN", "HEY CREN", "HEY QUAN", "HEY QUIN", "HEY KEWEN", "HEY CUE WEN", "HEY Q WEN", "OKAY QUEN", "HI QUEN"]
    known = {l.split()[0] for l in open("kws/tokens.txt", encoding="utf-8") if l.strip()}
    for w in ways: p = sp.encode(w, out_type=str); say("   ", w, p, all(x in known for x in p))
    D, Z = "Microsoft David Desktop", "Microsoft Zira Desktop"; V = [(D, r) for r in (-3, 0, 3)] + [(Z, r) for r in (-3, 0, 3)]
    yes = ["Hey Qwen", "Hey Quen", "Hey Kwen", "Hey Quen, what time is it?", "Hey Kwen, turn on dark mode.", "Hey, Quen!"]
    no = ["Hey, when is the meeting?", "Hey Gwen, how are you?", "The queen went to the market, and then she came home.", "They went in the afternoon.", "Hey, can we go now?", "I would like a frequent flyer card.", "Hey Siri, what time is it?", "Hey Quentin, come here.",
          "The quick brown fox jumps over the lazy dog, while the rain keeps falling on the old town and nobody seems to mind it.", "He questioned whether the quest was worth it."]
    L = [(f"y{i}-{j}", v, r, t) for i, t in enumerate(yes) for j, (v, r) in enumerate(V)] + [(f"n{i}-{j}", v, r, t) for i, t in enumerate(no) for j, (v, r) in enumerate(V)]; speak(L)
    enc = [n for n in os.listdir("kws") if n.startswith("encoder")]; say(enc)
    def pick(k): return "kws/" + sorted((n for n in os.listdir("kws") if n.startswith(k) and n.endswith(".onnx")), key=lambda n: ("int8" not in n, "chunk-16" in n, n))[0]
    def load(path):
        with wave.open(path) as w: return np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16).astype(np.float32) / 32768
    for name, set_ in {"one": ways[:1], "few": ["HEY QUEN", "HEY KWEN", "HEY CUEN", "HEY QUIN"], "more": ["HEY QUEN", "HEY KWEN", "HEY CUEN", "HEY GWEN", "HEY QUINN", "HEY QUIN", "HEY WHEN", "HEY QUEEN", "HEY KEWEN"]}.items():
        for thr, score in ((0.25, 1.0), (0.15, 1.5), (0.1, 2.0)):
            open("kw.txt", "w", encoding="utf-8").write("\n".join(" ".join(sp.encode(w, out_type=str)) + " @" + w.replace(" ", "_") for w in set_ if all(x in known for x in sp.encode(w, out_type=str))))
            k = sherpa_onnx.KeywordSpotter(tokens="kws/tokens.txt", encoder=pick("encoder"), decoder=pick("decoder"), joiner=pick("joiner"), num_threads=1, keywords_file="kw.txt", keywords_score=score, keywords_threshold=thr, provider="cpu")
            hit, false, cpu, dur = 0, [], 0.0, 0.0
            for n, v, r, t in L:
                x = np.concatenate([np.zeros(8000, np.float32), load(f"wav/{n}.wav"), np.zeros(12800, np.float32)]); st = k.create_stream(); t0 = time.process_time(); got = ""
                for c in range(0, len(x), 1600):
                    st.accept_waveform(16000, x[c:c+1600])
                    while k.is_ready(st):
                        k.decode_stream(st); g = k.get_result(st)
                        if g: got = got or g; k.reset_stream(st)
                cpu += time.process_time() - t0; dur += len(x) / 16000
                if n[0] == "y": hit += bool(got)
                elif got: false.append((t[:30], got))
            say(f"   {name} threshold {thr} score {score}: {hit}/{len(yes)*len(V)} heard, {len(false)}/{len(no)*len(V)} wrong {sorted(set(false))[:8]}, {cpu/dur*100:.1f}% of a core")
