"""How often "Hey Qwen" is understood when many different people say it, and how often it is heard where nobody has
said it: with the recogniser that Wapples uses, and the 904 voices of a free speech model."""
import glob, multiprocessing as mp, os, random, sys, time
import numpy as np
import sherpa_onnx as so

KWS = glob.glob("sherpa-onnx-kws-zipformer-zh-en-3M*")[0]
TTS = glob.glob("vits-piper-en_US-libritts_r-medium")[0]
one = lambda p: glob.glob(f"{KWS}/{p}")[0]
VARIANTS = {
    "as it is": ["HH EY1 K W EH1 N"],
    "and Kwin, Kwun": ["HH EY1 K W EH1 N", "HH EY1 K W IH1 N", "HH EY1 K W AH0 N"],
    "and Hi": ["HH EY1 K W EH1 N", "HH AY1 K W EH1 N"],
}
CALLS = ["Hey Kwen.", "Hey Kwen, what's the weather like tomorrow?", "Hey Kwen! Set a timer for five minutes."]
NEAR = ["Hey Gwen, how are you today?", "Hey, when are you coming home?", "Hey Ken, look at this.", "They went home at ten.", "Say when it is enough.",
        "He can win the game.", "Okay then, see you later.", "The queen waved at them.", "Hey, can we go now?", "I hate when that happens.", "Hey Quentin, wait for me.",
        "Every now and again he quenched his thirst."]
READ = ["The old lighthouse stands on a cliff above the sea and has shown ships the way for many years. People from the village climb up to it on Sundays and bring their children, who count the steps.",
        "On Monday the committee met again to talk about the new bridge. Nobody could agree on the color, and when the meeting ended, they had only settled that it should be painted before winter.",
        "She opened the window and listened. Somewhere down the street a radio played an old song, and a dog barked at a passing car. Then everything was quiet again, and she went back to her book.",
        "To make the soup, cut the onions and the carrots into small pieces and fry them gently in butter. Add the stock and let it simmer for twenty minutes, then season it with salt, pepper and a little lemon."]

def voice():
    c = so.OfflineTtsConfig(model=so.OfflineTtsModelConfig(vits=so.OfflineTtsVitsModelConfig(model=glob.glob(f"{TTS}/*.onnx")[0], lexicon="", data_dir=f"{TTS}/espeak-ng-data", tokens=f"{TTS}/tokens.txt"), num_threads=1, provider="cpu"))
    return so.OfflineTts(c)

def speak(jobs):
    t, out = voice(), []
    for text, sid, pace in jobs:
        a = t.generate(text, sid=sid, speed=pace); s = np.array(a.samples, dtype=np.float32)
        n = int(len(s) * 16000 / a.sample_rate); out.append((text, sid, np.interp(np.arange(n) * a.sample_rate / 16000, np.arange(len(s)), s).astype(np.float32)))
    return out

def noise(n, rng):
    w = np.fft.rfft(rng.standard_normal(n)); f = np.maximum(np.arange(len(w)), 1); p = np.fft.irfft(w / np.sqrt(f), n); return (p / (np.sqrt(np.mean(p ** 2)) + 1e-9)).astype(np.float32)

def room(s, snr, seed):
    """Quiet before and after it, at the loudness of somebody at a desk, with so much noise."""
    rng = np.random.default_rng(seed); s = np.concatenate([np.zeros(12000, np.float32), s, np.zeros(16000, np.float32)]); loud = np.sqrt(np.mean(s ** 2)) + 1e-9; s = s * (0.05 / loud)
    return s if snr is None else s + noise(len(s), rng) * 0.05 * 10 ** (-snr / 20)

def spot(args):
    name, score, threshold, sounds = args
    f = f"/tmp/words-{os.getpid()}.txt"; open(f, "w").write("\n".join(f"{w} @hey_qwen" for w in VARIANTS[name]) + "\n")
    k = so.KeywordSpotter(tokens=one("tokens.txt"), encoder=one("encoder*chunk-16-left-64.int8.onnx"), decoder=one("decoder*chunk-16-left-64.onnx"), joiner=one("joiner*chunk-16-left-64.int8.onnx"), num_threads=1, keywords_file=f, keywords_score=score, keywords_threshold=threshold, num_trailing_blanks=1, max_active_paths=4, provider="cpu")
    hits = []
    for kind, text, sid, s in sounds:
        st, n = k.create_stream(), 0
        for i in range(0, len(s), 1280):
            st.accept_waveform(16000, s[i:i + 1280])
            while k.is_ready(st):
                k.decode_stream(st)
                if k.get_result(st): n += 1; k.reset_stream(st)
        if n: hits.append((kind, text, sid))
    return name, score, threshold, hits

if __name__ == "__main__":
    random.seed(5); who = random.sample(range(904), 64); jobs = [(t, s, random.choice([0.9, 1.0, 1.1, 1.2])) for s in who for t in CALLS]
    jobs += [(t, s, 1.0) for s in who[:24] for t in NEAR] + [(t, s, 1.0) for s in who[:40] for t in READ]
    t0 = time.time(); N = os.cpu_count()
    with mp.Pool(N) as p: said = [x for part in p.map(speak, [jobs[i::N] for i in range(N)]) for x in part]
    sounds = []
    for i, (t, sid, s) in enumerate(said):
        if t in CALLS: sounds += [("quiet", t, sid, room(s, None, i)), ("20 dB", t, sid, room(s, 20, i)), ("10 dB", t, sid, room(s, 10, i))]
        else: sounds.append(("near" if t in NEAR else "read", t, sid, room(s, 20, i)))
    many = {k: sum(x[0] == k for x in sounds) for k in ("quiet", "20 dB", "10 dB", "near", "read")}; hours = sum(len(x[3]) for x in sounds if x[0] == "read") / 16000 / 3600
    print(f"{len(said)} sentences by {len(who)} people after {time.time() - t0:.0f} s; {hours:.2f} hours of reading; {many}", flush=True)
    todo = [(v, s, t, sounds) for v, s, t in [("as it is", 1.0, 0.25), ("as it is", 1.5, 0.25), ("as it is", 2.0, 0.25), ("as it is", 1.5, 0.15), ("as it is", 2.0, 0.15), ("as it is", 3.0, 0.15), ("and Kwin, Kwun", 1.0, 0.25), ("and Kwin, Kwun", 1.5, 0.2), ("and Kwin, Kwun", 2.0, 0.15), ("and Hi", 1.5, 0.2)]]
    with mp.Pool(N) as p:
        for name, score, threshold, hits in p.imap(spot, todo):
            of = lambda k: sum(h[0] == k for h in hits)
            print(f"{name}, score {score}, threshold {threshold}: " + ", ".join(f"{k} {100 * of(k) / many[k]:.0f}%" for k in ("quiet", "20 dB", "10 dB")) + f"; near {of('near')} of {many['near']}; reading {of('read')}", flush=True)
            if score == 1.0 and name == "as it is" or threshold == 0.15 and score == 2.0:
                from collections import Counter
                print("   near:", Counter(h[1] for h in hits if h[0] == "near").most_common(6), flush=True)
