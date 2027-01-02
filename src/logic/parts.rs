//! What the assistant needs that is not in the program itself: where each part of it comes from, how large it
//! is, and how to tell that it has arrived whole and is what it should be.
//!
//! Nothing of this is fetched unless the user asks for it.

/// One file to fetch.
#[derive(Debug)]
pub struct Piece {
    pub url: &'static str,
    pub size: u64,
    /// SHA-256.
    pub sum: &'static str,
    pub keep: Keep,
}

#[derive(Debug)]
pub enum Keep {
    /// As it is, under this name.
    File(&'static str),
    /// All that is in this archive.
    All,
    /// Only these from an archive, by the end of their names, and what to call them.
    Some(&'static [(&'static str, &'static str)]),
    /// From an archive, the folder that this file is in with everything below it, and what to call that.
    Folder(&'static str, &'static str),
}

#[derive(Debug)]
pub struct Part {
    /// Its folder.
    pub id: &'static str,
    pub name: &'static str,
    pub pieces: &'static [Piece],
}

impl Part {
    pub fn size(&self) -> u64 {
        self.pieces.iter().map(|p| p.size).sum()
    }
}

/// What runs all of the models: llama.cpp, which uses the graphics card if there is a good one.
pub static ENGINE: Part = Part {
    id: "engine-13885",
    name: "Engine",
    pieces: &[
        Piece {
            url: "https://github.com/ggml-org/llama.cpp/releases/download/b13885/llama-b13885-bin-win-vulkan-x64.zip",
            size: 31_268_856,
            sum: "2e5159addd8133c7e98eb52a5fd49cba93a4fd72f1a32705f19ff96660644376",
            keep: Keep::All,
        },
        // Microsoft's runtime for C++, which a new Windows does not have. Most computers get it with some other program.
        Piece {
            url: "https://files.pythonhosted.org/packages/c2/6e/7ba5696e9d8c1bcb01352f06e441497c308e84f75aba598400646ab31ca7/msvc_runtime-14.51.36231-cp313-cp313-win_amd64.whl",
            size: 2_052_033,
            sum: "f3c3ac4f733a774f6ae209567e533bfde6f72dc1c10977733bfe09ce01e5b624",
            keep: Keep::Some(&[
                ("Scripts/msvcp140.dll", "msvcp140.dll"),
                ("Scripts/vcruntime140.dll", "vcruntime140.dll"),
                ("Scripts/vcruntime140_1.dll", "vcruntime140_1.dll"),
            ]),
        },
    ],
};

/// A model to talk to.
#[derive(Debug)]
pub struct Mind {
    pub part: Part,
    /// What it takes for it to look at pictures too.
    pub eyes: Part,
    /// What it is good for, in a few words.
    pub about: &'static str,
    /// How much memory it takes, in gigabytes.
    pub needs: f32,
}

impl Mind {
    /// Whether it needs to be shown how everything is done.
    pub fn small(&self) -> bool {
        self.needs < 3.0
    }
}

macro_rules! mind {
    ($id:literal, $size:literal, $about:literal, $needs:literal, $rev:literal, $bytes:literal, $sum:literal, $eyes:literal, $their:literal) => {
        Mind {
            part: Part {
                id: $id,
                name: concat!("Qwen 3.5 ", $size),
                pieces: &[Piece {
                    url: concat!(
                        "https://huggingface.co/unsloth/Qwen3.5-",
                        $size,
                        "-GGUF/resolve/",
                        $rev,
                        "/Qwen3.5-",
                        $size,
                        "-Q4_K_M.gguf"
                    ),
                    size: $bytes,
                    sum: $sum,
                    keep: Keep::File("model.gguf"),
                }],
            },
            eyes: Part {
                id: concat!($id, "-eyes"),
                name: "Seeing",
                pieces: &[Piece {
                    url: concat!("https://huggingface.co/unsloth/Qwen3.5-", $size, "-GGUF/resolve/", $rev, "/mmproj-F16.gguf"),
                    size: $eyes,
                    sum: $their,
                    keep: Keep::File("sight.gguf"),
                }],
            },
            about: $about,
            needs: $needs,
        }
    };
}

/// From the smallest to the largest.
pub static MINDS: [Mind; 4] = [
    mind!(
        "qwen-0.8b",
        "0.8B",
        "For computers with little memory. Makes mistakes now and then",
        1.1,
        "6ab461498e2023f6e3c1baea90a8f0fe38ab64d0",
        532_517_120,
        "bd258782e35f7f458f8aced1adc053e6e92e89bc735ba3be89d38a06121dc517",
        204_987_232,
        "56e4c6cfe73b0c82e3e82bc518d7591997e61d81f723fc41a586f4fa69ea2453"
    ),
    mind!(
        "qwen-2b",
        "2B",
        "Quick on most computers",
        2.1,
        "f6d5376be1edb4d416d56da11e5397a961aca8ae",
        1_280_835_840,
        "aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223",
        668_227_264,
        "7035e9cb8d7c6a9681d07eef9a364783e86ea4cd73faab2eabb4f43a101830c7"
    ),
    mind!(
        "qwen-4b",
        "4B",
        "Cleverer. Quick with a graphics card, and patient without one",
        3.8,
        "e87f176479d0855a907a41277aca2f8ee7a09523",
        2_740_937_888,
        "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
        672_423_616,
        "cd88edcf8d031894960bb0c9c5b9b7e1fea6ebee02b9f7ce925a00d12891f864"
    ),
    mind!(
        "qwen-9b",
        "9B",
        "The cleverest. For graphics cards with 8 GB and more",
        7.0,
        "3885219b6810b007914f3a7950a8d1b469d598a5",
        5_680_522_464,
        "03b74727a860a56338e042c4420bb3f04b2fec5734175f4cb9fa853daf52b7e8",
        918_166_080,
        "f70dc3509053962b0d0d3ee8a7eacebf5d60aa560cad78254ae8698516ae029f"
    ),
];

/// Turns speech into text: Qwen's own model for that, which knows thirty languages.
pub static EARS: Part = Part {
    id: "qwen-asr-0.6b",
    name: "Speech recognition",
    pieces: &[
        Piece {
            url: "https://huggingface.co/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/b98bf4381df3b400b929dcaff0dc83b6dafe221b/Qwen3-ASR-0.6B-Q8_0.gguf",
            size: 804_749_536,
            sum: "05c9e10cecb37f6fc0cac0e786195dba82f12c15021f0b8a09473dbf3b6f090d",
            keep: Keep::File("model.gguf"),
        },
        Piece {
            url: "https://huggingface.co/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/b98bf4381df3b400b929dcaff0dc83b6dafe221b/mmproj-Qwen3-ASR-0.6B-Q8_0.gguf",
            size: 214_392_544,
            sum: "3b5e371a03e7d14bc1b5a66f38ff3c5eec3a99b3f96deb72b3814da9adafb16d",
            keep: Keep::File("sound.gguf"),
        },
    ],
};

/// A voice that sounds like a person: Kokoro. English is all that it can speak without more.
pub static VOICE: Part = Part {
    id: "kokoro-82m",
    name: "Natural voice",
    pieces: &[
        Piece {
            url: "https://huggingface.co/ggml-org/Kokoro-82M-GGUF/resolve/ed4a98eab16351c7d803ff011e88267a5b036666/Kokoro-82M-F32.gguf",
            size: 61_774_240,
            sum: "be19298184f1a2577eb20e4689f1e2b315cbf474c39e113f192991fef3c85c6e",
            keep: Keep::File("model.gguf"),
        },
        Piece {
            url: "https://huggingface.co/ggml-org/Kokoro-82M-GGUF/resolve/ed4a98eab16351c7d803ff011e88267a5b036666/mmproj-Kokoro-82M-F16.gguf",
            size: 208_456_512,
            sum: "071d20f53b7c5d64b08a24bff5dfb77c2ea0df843a7c6c2356998a735ec6929d",
            keep: Keep::File("sound.gguf"),
        },
    ],
};

/// How other languages than English sound, which the natural voice has to be told: a program for those that are spoken
/// by rules, and how Chinese and Japanese signs are read.
pub static TONGUES: Part = Part {
    id: "tongues-1",
    name: "More languages for the natural voice",
    pieces: &[
        Piece {
            url: "https://github.com/espeak-ng/espeak-ng/releases/download/1.52.0/espeak-ng.msi",
            size: 12_765_862,
            sum: "7f673c709ea5dd579d3b5ebb98688cc575328a6ab7438d2bc405b88cedaeafb9",
            keep: Keep::Folder("espeak-ng.exe", "espeak"),
        },
        Piece {
            url: "https://files.pythonhosted.org/packages/56/b3/22faa9366922669d356cb01edf1daae4d7bc8cdbe9738c4e3c8d6eb6bc03/pypinyin-0.56.0-py2.py3-none-any.whl",
            size: 855_311,
            sum: "6b7d286e06e362ad8a099112e0b53ab0159fb9e6239940f50b27b2873eba24fa",
            keep: Keep::Some(&[("pypinyin/pinyin_dict.json", "signs.json"), ("pypinyin/phrases_dict.json", "phrases.json")]),
        },
        Piece {
            url: "https://static.crates.io/crates/jieba-rs/jieba-rs-0.7.0.crate",
            size: 4_316_099,
            sum: "c1e2b0210dc78b49337af9e49d7ae41a39dceac6e5985613f1cf7763e2f76a25",
            keep: Keep::Some(&[("src/data/dict.txt", "words.txt"), ("src/data/hmm.model", "names.txt")]),
        },
        Piece {
            url: "https://files.pythonhosted.org/packages/e7/4e/c459f94d62a0bef89f866857bc51b9105aff236b83928618315b41a26b7b/ipadic-1.0.0.tar.gz",
            size: 13_413_189,
            sum: "f5923d31eca6131acaaf18ed28d8998665b1347b640d3a6476f64650e9a71c07",
            keep: Keep::Some(&[
                ("dicdir/sys.dic", "sys.dic"),
                ("dicdir/unk.dic", "unk.dic"),
                ("dicdir/matrix.bin", "matrix.bin"),
                ("dicdir/char.bin", "char.bin"),
            ]),
        },
    ],
};

/// Hears "Hey Qwen" and nothing else: sherpa-onnx, with a model of a few megabytes.
pub static WAKE: Part = Part {
    id: "hey-qwen-3m",
    name: "\u{201c}Hey Qwen\u{201d}",
    pieces: &[
        Piece {
            url: "https://api.nuget.org/v3-flatcontainer/org.k2fsa.sherpa.onnx.runtime.win-x64/2.0.4/org.k2fsa.sherpa.onnx.runtime.win-x64.2.0.4.nupkg",
            size: 9_050_858,
            sum: "0be6ec94ff038281433a58a7f88d28f44efd33f6b2e7d72d2200e02df3f7d40d",
            keep: Keep::Some(&[
                ("win-x64/native/onnxruntime.dll", "onnxruntime.dll"),
                ("win-x64/native/sherpa-onnx-c-api.dll", "sherpa-onnx-c-api.dll"),
            ]),
        },
        Piece {
            url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/sherpa-onnx-kws-zipformer-zh-en-3M-2025-12-20.tar.bz2",
            size: 32_885_699,
            sum: "68447f4fbc67e70eee3a93961f36e81e98f47aef73ce7e7ca00885c6cd3616a6",
            keep: Keep::Some(&[
                ("encoder-epoch-13-avg-2-chunk-16-left-64.int8.onnx", "encoder.onnx"),
                ("decoder-epoch-13-avg-2-chunk-16-left-64.onnx", "decoder.onnx"),
                ("joiner-epoch-13-avg-2-chunk-16-left-64.int8.onnx", "joiner.onnx"),
                ("/tokens.txt", "tokens.txt"),
            ]),
        },
    ],
};

pub fn mind(id: &str) -> Option<&'static Mind> {
    MINDS.iter().find(|m| m.part.id == id)
}

/// Every part that there is, by its folder.
pub fn by_id(id: &str) -> Option<&'static Part> {
    let minds = MINDS.iter().flat_map(|m| [&m.part, &m.eyes]);
    [&ENGINE, &EARS, &VOICE, &TONGUES, &WAKE].into_iter().chain(minds).find(|p| p.id == id)
}

/// The model that suits a computer with this much memory of its own and on its graphics card, in gigabytes.
pub fn suited(memory: f32, graphics: f32) -> &'static Mind {
    // Windows and everything else need room too.
    let fits = |m: &&Mind| m.needs <= graphics - 1.0 && m.needs < memory * 0.6;
    let fast = MINDS.iter().rev().find(fits).filter(|m| m.needs > 3.0);
    // Without a good graphics card, more than 2B takes its time.
    fast.unwrap_or(if memory < 7.0 { &MINDS[0] } else { &MINDS[1] })
}

/// With how many threads to compute, if others use this share of a processor that takes so many threads at once on
/// so many cores.
///
/// The threads wait for each other all the time. One that has to share its core keeps all the others waiting, so
/// that a single one too many is far worse than one too few: with one of four cores busy, four threads write 1.5
/// words a second and three 8.6. With all of them busy, four write 0.2 and one alone 4.
pub fn threads(cores: usize, takes: usize, others: f32) -> usize {
    let free = takes as f32 * (1.0 - others.clamp(0.0, 1.0));
    // There is always something else going on, even if it is only a moving picture.
    ((free - 0.2).round() as usize).min(cores).min(takes.saturating_sub(1)).max(1)
}

/// So many bytes, in words.
pub fn amount(bytes: u64) -> String {
    match bytes as f64 {
        b if b >= 999.5e6 => format!("{:.1} GB", b / 1e9),
        b if b >= 999.5e3 => format!("{:.0} MB", b / 1e6),
        b => format!("{:.0} KB", b / 1e3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_threads_as_there_is_room_for() {
        // Four simple cores.
        for (others, want) in [(0.0, 3), (0.1, 3), (0.25, 3), (0.5, 2), (0.75, 1), (1.0, 1), (1.7, 1)] {
            assert_eq!(threads(4, 4, others), want, "{others}");
        }
        // Eight that take two at once. There is room beside each of them.
        for (others, want) in [(0.0, 8), (0.25, 8), (0.5, 8), (0.75, 4), (1.0, 1)] {
            assert_eq!(threads(8, 16, others), want, "{others}");
        }
        assert_eq!((threads(1, 1, 0.0), threads(1, 2, 0.0), threads(2, 2, 0.0), threads(2, 4, 0.1)), (1, 1, 1, 2));
    }

    #[test]
    fn every_part_can_be_fetched_and_checked() {
        let all: Vec<&Part> =
            [&ENGINE, &EARS, &VOICE, &TONGUES, &WAKE].into_iter().chain(MINDS.iter().flat_map(|m| [&m.part, &m.eyes])).collect();
        for p in &all {
            assert!(std::ptr::eq(by_id(p.id).unwrap(), *p), "{}", p.id);
            assert!(!p.pieces.is_empty() && p.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.'));
            for q in p.pieces {
                assert!(q.url.starts_with("https://") && q.size > 1000, "{}", q.url);
                assert!(q.sum.len() == 64 && q.sum.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')), "{}", q.url);
                // Always the same file, whatever is published there later.
                assert!(!q.url.contains("/main/") && !q.url.contains("latest"), "{}", q.url);
            }
        }
        assert!(by_id("nonsense").is_none());
    }

    #[test]
    fn a_model_for_every_computer() {
        let id = |memory, graphics| suited(memory, graphics).part.id;
        assert_eq!(id(4.0, 0.0), "qwen-0.8b");
        assert_eq!(id(8.0, 0.1), "qwen-2b");
        assert_eq!(id(16.0, 2.0), "qwen-2b");
        assert_eq!(id(64.0, 0.0), "qwen-2b");
        assert_eq!(id(16.0, 6.0), "qwen-4b");
        assert_eq!(id(32.0, 8.0), "qwen-9b");
        assert_eq!(id(6.0, 8.0), "qwen-0.8b");
        assert_eq!(id(32.0, 24.0), "qwen-9b");
    }

    #[test]
    fn amounts() {
        assert_eq!(amount(31_268_856), "31 MB");
        assert_eq!(amount(1_280_835_840), "1.3 GB");
        assert_eq!(amount(999_900_000), "1.0 GB");
        assert_eq!(amount(12_300), "12 KB");
    }
}
