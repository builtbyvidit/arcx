//! Which speech models exist, which are on this computer, and fetching one.
//!
//! Sizes and names were checked in December 2026 against the Hugging Face file
//! listings, https://alphacephei.com/vosk/models and its model-list.json, and the
//! Piper voices.json. Models whose licence forbids commercial use, is copyleft, or
//! is not stated are left out.

use crate::process::{command, curl, Temp};
use crate::python::Python;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

/// Where new models go: ARCX_MODELS, else a `models` folder beside the program.
pub fn folder() -> PathBuf {
    std::env::var_os("ARCX_MODELS").filter(|p| !p.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("models"))).unwrap_or_else(|| "models".into())
    })
}

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default()
}

pub struct Entry {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub megabytes: u32,
    pub recommended: bool,
    pub kind: Kind,
}

pub enum Kind {
    /// A Hugging Face repository holding a CTranslate2 model. The second value is
    /// a former name of the repository, still found in caches.
    Whisper { repo: &'static str, formerly: Option<&'static str>, newer: bool },
    Ggml,
    /// A language code as people write it, and the checksum the publisher lists.
    Vosk { language: &'static str, md5: &'static str },
    Piper { language: &'static str },
}

const fn ct2(id: &'static str, name: &'static str, repo: &'static str, megabytes: u32, newer: bool, about: &'static str) -> Entry {
    Entry { id, name, about, megabytes, recommended: false, kind: Kind::Whisper { repo, formerly: None, newer } }
}

pub const WHISPER: &[Entry] = &[
    ct2("tiny", "Whisper tiny", "Systran/faster-whisper-tiny", 78, false, "Fastest and least accurate. For very old PCs or a quick draft"),
    ct2("tiny.en", "Whisper tiny, English", "Systran/faster-whisper-tiny.en", 78, false, "As tiny, a little better on English"),
    Entry { recommended: true, ..ct2("base", "Whisper base", "Systran/faster-whisper-base", 148, false, "Best first choice on a 2-core PC with 4 GB: fair accuracy in many languages") },
    ct2("base.en", "Whisper base, English", "Systran/faster-whisper-base.en", 148, false, "As base, a little better on English"),
    ct2("small", "Whisper small", "Systran/faster-whisper-small", 486, false, "Clearly more accurate, about 1.5 GB of memory. Comfortable on 4 cores, slow on 2"),
    ct2("small.en", "Whisper small, English", "Systran/faster-whisper-small.en", 486, false, "As small, a little better on English"),
    ct2("distil-small.en", "Distil-Whisper small, English", "Systran/faster-distil-whisper-small.en", 336, true, "English only. A smaller, faster small.en with slightly more errors"),
    ct2("medium", "Whisper medium", "Systran/faster-whisper-medium", 1531, false, "Accurate, also in less common languages. Needs 8 GB of memory and patience"),
    ct2("medium.en", "Whisper medium, English", "Systran/faster-whisper-medium.en", 1531, false, "As medium, for English"),
    ct2("distil-medium.en", "Distil-Whisper medium, English", "Systran/faster-distil-whisper-medium.en", 792, true, "English only. Several times faster than medium.en, slightly less accurate"),
    Entry {
        id: "large-v3-turbo", name: "Whisper large v3 turbo", megabytes: 1622, recommended: false,
        about: "Close to the best accuracy at a fraction of the time of large. For 6 or more cores and 8 GB",
        kind: Kind::Whisper { repo: "dropbox-dash/faster-whisper-large-v3-turbo", formerly: Some("mobiuslabsgmbh/faster-whisper-large-v3-turbo"), newer: true },
    },
    ct2("distil-large-v3", "Distil-Whisper large v3, English", "Systran/faster-distil-whisper-large-v3", 1517, true, "English only. Near large-v3 accuracy, much faster. For 6 or more cores"),
    ct2("distil-large-v3.5", "Distil-Whisper large v3.5, English", "distil-whisper/distil-large-v3.5-ct2", 1517, true, "English only. A later training of distil-large-v3 at the same size"),
    ct2("large-v2", "Whisper large v2", "Systran/faster-whisper-large-v2", 3090, false, "The earlier large model, steadier than v3 on some recordings. Very slow without a strong processor"),
    ct2("large-v3", "Whisper large v3", "Systran/faster-whisper-large-v3", 3091, true, "Most accurate Whisper. Very slow without a strong processor"),
];

const fn ggml(id: &'static str, name: &'static str, megabytes: u32, about: &'static str) -> Entry {
    Entry { id, name, about, megabytes, recommended: false, kind: Kind::Ggml }
}

/// Files named `ggml-<id>.bin` in https://huggingface.co/ggerganov/whisper.cpp
pub const GGML: &[Entry] = &[
    ggml("tiny-q5_1", "Whisper tiny, compressed", 32, "Smallest download. A rough draft on any PC"),
    ggml("tiny", "Whisper tiny", 78, "Fastest and least accurate, about 0.3 GB of memory"),
    ggml("tiny.en", "Whisper tiny, English", 78, "As tiny, a little better on English"),
    Entry { recommended: true, ..ggml("base-q5_1", "Whisper base, compressed", 60, "Best first choice on a 2-core PC with 4 GB") },
    ggml("base", "Whisper base", 148, "Fair accuracy, about 0.4 GB of memory"),
    ggml("base.en", "Whisper base, English", 148, "As base, a little better on English"),
    ggml("small-q5_1", "Whisper small, compressed", 190, "Clearly more accurate than base. Comfortable on 4 cores"),
    ggml("small", "Whisper small", 488, "As above without compression, about 0.9 GB of memory"),
    ggml("small.en", "Whisper small, English", 488, "As small, a little better on English"),
    ggml("medium-q5_0", "Whisper medium, compressed", 539, "Accurate, slow without 6 or more cores"),
    ggml("medium", "Whisper medium", 1534, "As above without compression, about 2.1 GB of memory"),
    ggml("large-v3-turbo-q5_0", "Whisper large v3 turbo, compressed", 574, "Best accuracy for its size. For 6 or more cores"),
    ggml("large-v3-turbo", "Whisper large v3 turbo", 1625, "As above without compression"),
    ggml("large-v3-q5_0", "Whisper large v3, compressed", 1081, "Most accurate. Very slow without a strong processor"),
    ggml("large-v3", "Whisper large v3", 3095, "As above without compression, about 3.9 GB of memory"),
];

const SMALL: &str = "Light and fast: about 0.3 GB of memory, fine on a 2-core PC. No punctuation, more errors than Whisper";
const BIG: &str = "More accurate than the small one, but can need many GB of memory. No punctuation";
const GRAPH: &str = "Between small and big in accuracy and memory. No punctuation";

const ONLY: &str = "The only one for this language. May need several GB of memory. No punctuation";

const fn vosk(id: &'static str, name: &'static str, language: &'static str, megabytes: u32, about: &'static str, md5: &'static str) -> Entry {
    Entry { id, name, about, megabytes, recommended: false, kind: Kind::Vosk { language, md5 } }
}

/// Files named `<id>.zip` in https://alphacephei.com/vosk/models/
pub const VOSK: &[Entry] = &[
    Entry { recommended: true, ..vosk("vosk-model-small-en-us-0.15", "US English, small", "en", 41, SMALL, "09ab50ccd62b674cbaa231b825f9c1cb") },
    vosk("vosk-model-en-us-0.22-lgraph", "US English, medium", "en", 131, GRAPH, "2df36985f8ed8eb7b78476cadcdab48f"),
    vosk("vosk-model-en-us-0.22", "US English, big", "en", 1913, BIG, "228741ed058893e403dce60bdd659f42"),
    vosk("vosk-model-en-us-0.42-gigaspeech", "US English, big, for podcasts", "en", 2424, BIG, "db1202c15b40ea4b1ec27b85a90dffbe"),
    vosk("vosk-model-small-en-gb-0.15", "British English, small", "en", 43, SMALL, "6afd611b04b2b47c129c3615dc502383"),
    vosk("vosk-model-en-gb-0.1", "British English, big", "en", 295, BIG, "5d50d39d28fa652e2df0742d2300eb44"),
    vosk("vosk-model-small-en-in-0.4", "Indian English, small", "en", 38, SMALL, "62fd085f33c8c5fc01a235030e2a1fe3"),
    vosk("vosk-model-en-in-0.5", "Indian English, big", "en", 971, BIG, "0c203ec203f471fc3482aba52853ee1d"),
    vosk("vosk-model-small-hi-0.22", "Hindi, small", "hi", 44, SMALL, "80f1265262c9a8a515f2707498e1b485"),
    vosk("vosk-model-hi-0.22", "Hindi, big", "hi", 1562, BIG, "247e9d0fb3ee0a6c520162554d902e2a"),
    vosk("vosk-model-small-gu-0.42", "Gujarati, small", "gu", 108, SMALL, "4595a6f0cc0c88fee6eec7d80496fc10"),
    vosk("vosk-model-gu-0.42", "Gujarati, big", "gu", 751, BIG, "b0ca9c90014cbf85a489019894ddbbe2"),
    vosk("vosk-model-small-te-0.42", "Telugu, small", "te", 61, SMALL, "ae3c093fd7dd883d462983b15900ca61"),
    vosk("vosk-model-small-es-0.42", "Spanish, small", "es", 40, SMALL, "2d5c94f9859a84881a0ef744738ebd31"),
    vosk("vosk-model-es-0.42", "Spanish, big", "es", 1485, BIG, "83f83e045a4537c53ed5ed42f959bf6d"),
    vosk("vosk-model-small-fr-0.22", "French, small", "fr", 42, SMALL, "8873b1234503f6edd55f54bfff31cf3e"),
    vosk("vosk-model-fr-0.22", "French, big", "fr", 1523, BIG, "12662b25b4d35059ec05e3a75a27841e"),
    vosk("vosk-model-small-de-0.15", "German, small", "de", 46, SMALL, "4f21f92c0897b48287ef8839420608eb"),
    vosk("vosk-model-de-0.21", "German, big", "de", 2032, BIG, "23298ddeb602739016956144ac4c74de"),
    vosk("vosk-model-small-pt-0.3", "Portuguese, small", "pt", 32, SMALL, "458c69371c5a0b9ab6ee8fa417bf89da"),
    vosk("vosk-model-small-it-0.22", "Italian, small", "it", 50, SMALL, "fbd8f9c72cbb8c3dfa3e4581bd3585f4"),
    vosk("vosk-model-it-0.22", "Italian, big", "it", 1307, BIG, "973cf0adc17ea0acd042d079bba67a94"),
    vosk("vosk-model-small-nl-0.22", "Dutch, small", "nl", 40, SMALL, "4582e1f20d6849099da08511f9797017"),
    vosk("vosk-model-small-ru-0.22", "Russian, small", "ru", 46, SMALL, "d1759dc83eb8fd87850129afbd9f4b7b"),
    vosk("vosk-model-ru-0.42", "Russian, big", "ru", 1938, BIG, "ae356c0fc8879deed1982d879f40880a"),
    vosk("vosk-model-small-uk-v3-small", "Ukrainian, small", "uk", 144, SMALL, "3188e41b4a38369d8b9527d0149616ab"),
    vosk("vosk-model-uk-v3", "Ukrainian, big", "uk", 371, BIG, "138fb6e39f858619527030f064c0a8fc"),
    vosk("vosk-model-small-pl-0.22", "Polish, small", "pl", 53, SMALL, "91cbbd6231320467da672be31827b6ac"),
    vosk("vosk-model-small-cs-0.4-rhasspy", "Czech, small", "cs", 46, SMALL, "df5ddac5ee8632f6b46a6fc751953286"),
    vosk("vosk-model-small-sv-rhasspy-0.15", "Swedish, small", "sv", 304, SMALL, "5ae431c65fe8636692118792daa22ecc"),
    vosk("vosk-model-small-ca-0.4", "Catalan, small", "ca", 43, SMALL, "5dc7901815fef3dc8b784b31f309385c"),
    vosk("vosk-model-el-gr-0.7", "Greek, big", "el", 1115, ONLY, "3a00ab31d11a15d1d5ace08b47c82bdf"),
    vosk("vosk-model-small-tr-0.3", "Turkish, small", "tr", 37, SMALL, "198511631860597639a0ebf779263fcf"),
    vosk("vosk-model-small-ar-tn-0.1-linto", "Tunisian Arabic, small", "ar", 166, SMALL, "67bbe16beaa17e6cf14f8c295ee5ddd1"),
    vosk("vosk-model-small-fa-0.42", "Persian, small", "fa", 53, SMALL, "cc2b18af256ffab2c44055f6a02ecb3d"),
    vosk("vosk-model-fa-0.42", "Persian, big", "fa", 1667, BIG, "c47c8e497e35e5e3a27cb71c4f0af275"),
    vosk("vosk-model-small-cn-0.22", "Chinese, small", "zh", 44, SMALL, "d1a8e82933dcc7632667c036b0bb3dbb"),
    vosk("vosk-model-cn-0.22", "Chinese, big", "zh", 1359, BIG, "c050f6849398ceecfa723cca69b8c67d"),
    vosk("vosk-model-small-ja-0.22", "Japanese, small", "ja", 50, SMALL, "0e3163dd62dfb0d823353718ac3cbf79"),
    vosk("vosk-model-ja-0.22", "Japanese, big", "ja", 1046, BIG, "e7ab21ff213aff2edf1f04724487846c"),
    vosk("vosk-model-small-ko-0.22", "Korean, small", "ko", 87, SMALL, "fa8029a173787a159e0e72fe6135f890"),
    vosk("vosk-model-small-vn-0.4", "Vietnamese, small", "vi", 34, SMALL, "b31b474a1ef75488c5fa575f8e2a1269"),
    vosk("vosk-model-small-kz-0.42", "Kazakh, small", "kk", 60, SMALL, "1c7dc487ac5e0c24acfa7566c106ba2d"),
    vosk("vosk-model-small-uz-0.22", "Uzbek, small", "uz", 51, SMALL, "4d75acfef76fe919c8fb68cd1179c182"),
    vosk("vosk-model-small-ky-0.42", "Kyrgyz, small", "ky", 51, SMALL, "541eb45589c2b6f8350905086a76f072"),
    vosk("vosk-model-small-tg-0.22", "Tajik, small", "tg", 52, SMALL, "fca4e40de915a5bd2f30e32d60af45c0"),
    vosk("vosk-model-small-ka-0.42", "Georgian, small", "ka", 46, SMALL, "7e95b6a69b60a5f1c45e29d1cd2ac353"),
    vosk("vosk-model-small-eo-0.42", "Esperanto, small", "eo", 44, SMALL, "3e9319ca789fa06fd3efa68d51c85d6b"),
    vosk("vosk-model-br-0.8", "Breton", "br", 82, ONLY, "18270cfa6927acfc380f0af17f16511c"),
];

const fn piper(id: &'static str, name: &'static str, language: &'static str, megabytes: u32, about: &'static str) -> Entry {
    Entry { id, name, about, megabytes, recommended: false, kind: Kind::Piper { language } }
}

/// Voices from https://huggingface.co/rhasspy/piper-voices whose recordings are
/// public domain, CC0 or CC BY. Several popular ones (Lessac, Ryan, Amy and the
/// Hindi voices) are not listed: their terms are research-only, non-commercial or unclear.
pub const PIPER: &[Entry] = &[
    piper("en_US-joe-medium", "Joe", "en-US", 63, "Natural US English man. CC0 recordings"),
    piper("en_US-norman-medium", "Norman", "en-US", 64, "Natural US English man. Public domain recordings"),
    piper("en_US-kristin-medium", "Kristin", "en-US", 64, "Natural US English woman. Public domain recordings"),
    piper("en_US-ljspeech-medium", "LJ", "en-US", 64, "Natural US English woman. Public domain recordings"),
    piper("en_GB-alba-medium", "Alba", "en-GB", 63, "Natural Scottish English woman. CC BY 4.0: credit the voice"),
    piper("en_GB-cori-medium", "Cori", "en-GB", 63, "Natural British English woman. CC BY 4.0: credit the voice"),
    piper("es_ES-davefx-medium", "Davefx", "es-ES", 63, "Natural Spanish man. CC0 recordings"),
    piper("fr_FR-siwis-medium", "Siwis", "fr-FR", 63, "Natural French woman. CC BY 4.0: credit the voice"),
    piper("de_DE-thorsten-medium", "Thorsten", "de-DE", 63, "Natural German man. CC0 recordings"),
    piper("pt_BR-faber-medium", "Faber", "pt-BR", 63, "Natural Brazilian Portuguese man. CC0 recordings"),
];

const GGML_REPO: &str = "ggerganov/whisper.cpp";
const PIPER_REPO: &str = "rhasspy/piper-voices";

impl Entry {
    pub fn english_only(&self) -> bool { self.id.contains(".en") || self.id.starts_with("distil-") }

    /// Codes the model understands; empty means the many languages of Whisper.
    pub fn language(&self) -> &'static str {
        match self.kind {
            Kind::Vosk { language, .. } | Kind::Piper { language } => language,
            _ if self.english_only() => "en",
            _ => "",
        }
    }

    /// The web page a person can look at before agreeing to a download.
    pub fn source(&self) -> String {
        match self.kind {
            Kind::Whisper { repo, .. } => format!("https://huggingface.co/{repo}"),
            Kind::Ggml => format!("https://huggingface.co/{GGML_REPO}"),
            Kind::Vosk { .. } => "https://alphacephei.com/vosk/models".into(),
            Kind::Piper { .. } => format!("https://huggingface.co/{PIPER_REPO}"),
        }
    }

    /// Where the model is on this computer, if it is complete.
    pub fn locate(&self) -> Option<PathBuf> {
        let ours = folder();
        let mut places: Vec<PathBuf> = Vec::new();
        match self.kind {
            Kind::Whisper { repo, formerly, .. } => {
                places.extend([ours.join("faster-whisper").join(self.id), ours.join(self.id), ours.join(repo.rsplit('/').next().unwrap_or(repo))]);
                for name in [Some(repo), formerly].into_iter().flatten() { places.extend(hugging_face(name)); }
                places.into_iter().find(|p| is_whisper(p) && size(&p.join("model.bin")) >= self.least())
            }
            Kind::Ggml => {
                let file = format!("ggml-{}.bin", self.id);
                places.extend([ours.join("ggml").join(&file), ours.join(&file)]);
                places.extend(hugging_face(GGML_REPO).into_iter().map(|p| p.join(&file)));
                places.into_iter().find(|p| size(p) >= self.least())
            }
            Kind::Vosk { .. } => vosk_folders().into_iter().map(|p| p.join(self.id)).find(|p| is_vosk(p)),
            Kind::Piper { .. } => {
                let file = format!("{}.onnx", self.id);
                piper_folders().into_iter().map(|p| p.join(&file)).find(|p| size(p) >= self.least() && p.with_extension("onnx.json").is_file())
            }
        }
    }

    /// A partly written file must not count as installed.
    fn least(&self) -> u64 { u64::from(self.megabytes) * 950_000 }

    /// Fetches the model into ARCX_MODELS. Only called once the person has agreed.
    pub fn download(&self, python: Option<&Python>, progress: &mut dyn FnMut(f32, &str)) -> Result<PathBuf, String> {
        let hub = |repo: &str, file: &str| format!("https://huggingface.co/{repo}/resolve/main/{file}");
        let label = format!("Downloading {} ({} MB)", self.name, self.megabytes);
        let whole = u64::from(self.megabytes) * 1_000_000;
        let mut tell = |bytes: u64| progress((bytes as f32 / whole as f32).min(1.0), &label);
        let target = match self.kind {
            Kind::Whisper { repo, newer, .. } => {
                let target = folder().join("faster-whisper").join(self.id);
                // Built beside the final folder and renamed, so a half-finished model is never used.
                let work = with_suffix(&target, ".part");
                let small: &[&str] = if newer { &["config.json", "tokenizer.json", "vocabulary.json", "preprocessor_config.json"] } else { &["config.json", "tokenizer.json", "vocabulary.txt"] };
                for file in small { fetch(&hub(repo, file), &work.join(file), &mut |_| {})?; }
                fetch(&hub(repo, "model.bin"), &work.join("model.bin"), &mut tell)?;
                if target.exists() { std::fs::remove_dir_all(&target).map_err(|e| format!("Could not replace {}: {e}", target.display()))?; }
                std::fs::rename(&work, &target).map_err(|e| format!("Could not move the model to {}: {e}", target.display()))?;
                target
            }
            Kind::Ggml => {
                let target = folder().join("ggml").join(format!("ggml-{}.bin", self.id));
                fetch(&hub(GGML_REPO, &format!("ggml-{}.bin", self.id)), &target, &mut tell)?;
                target
            }
            Kind::Vosk { md5, .. } => {
                let python = python.ok_or("Unpacking a Vosk model needs Python.")?;
                let target = folder().join("vosk").join(self.id);
                let archive = Temp(with_suffix(&target, ".zip"));
                fetch(&format!("https://alphacephei.com/vosk/models/{}.zip", self.id), &archive.0, &mut tell)?;
                progress(1.0, "Unpacking the model");
                unpack(python, &archive.0, &target, md5)?;
                target
            }
            Kind::Piper { .. } => {
                let target = folder().join("piper").join(format!("{}.onnx", self.id));
                let mut parts = self.id.split('-');
                let (code, name, quality) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
                let path = format!("{}/{code}/{name}/{quality}/{}.onnx", code.split('_').next().unwrap_or(""), self.id);
                fetch(&hub(PIPER_REPO, &format!("{path}.json")), &target.with_extension("onnx.json"), &mut |_| {})?;
                fetch(&hub(PIPER_REPO, &path), &target, &mut tell)?;
                target
            }
        };
        self.locate().ok_or_else(|| format!("{} was downloaded to {} but is not the expected size. Delete it and try again.", self.name, target.display()))
    }
}

pub fn unpack(python: &Python, archive: &Path, target: &Path, md5: &str) -> Result<(), String> {
    let request = json!({"task": "unpack", "archive": archive, "folder": target, "md5": md5});
    python.run(request, |_| Ok(()), &mut |_| {}).map_err(|e| format!("The downloaded model could not be unpacked. {e}"))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn size(path: &Path) -> u64 { std::fs::metadata(path).map_or(0, |m| m.len()) }

/// Without its own tokenizer file, faster-whisper would go to the network for one.
pub fn is_whisper(p: &Path) -> bool {
    ["config.json", "model.bin", "tokenizer.json"].iter().all(|f| p.join(f).is_file()) && ["vocabulary.txt", "vocabulary.json"].iter().any(|f| p.join(f).is_file())
}

/// Vosk models come in two layouts.
pub fn is_vosk(p: &Path) -> bool { p.join("am/final.mdl").is_file() || p.join("final.mdl").is_file() }

/// Finished copies of a repository in the Hugging Face cache, the current one first.
fn hugging_face(repo: &str) -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let hub = env("HF_HUB_CACHE").or_else(|| env("HUGGINGFACE_HUB_CACHE")).or_else(|| Some(env("HF_HOME")?.join("hub"))).unwrap_or_else(|| home().join(".cache/huggingface/hub"));
    let base = hub.join(format!("models--{}", repo.replace('/', "--")));
    let current = std::fs::read_to_string(base.join("refs/main")).ok().map(|r| base.join("snapshots").join(r.trim()));
    current.into_iter().chain(folders(&base.join("snapshots"))).collect()
}

fn vosk_folders() -> Vec<PathBuf> {
    let ours = folder();
    let named = std::env::var_os("VOSK_MODEL_PATH").map(PathBuf::from);
    [ours.join("vosk"), ours].into_iter().chain(named).chain([home().join("AppData/Local/vosk"), home().join(".cache/vosk")]).collect()
}

pub fn piper_folders() -> Vec<PathBuf> { vec![folder().join("piper"), folder()] }

fn listing(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.sort();
    all
}
fn folders(dir: &Path) -> Vec<PathBuf> { listing(dir).into_iter().filter(|p| p.is_dir()).collect() }

/// Models the person put in ARCX_MODELS that are not in the lists above.
pub fn extras(engine: &str) -> Vec<(String, PathBuf)> {
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let known = |id: &str| WHISPER.iter().chain(GGML).chain(VOSK).chain(PIPER).any(|m| m.id == id);
    let found: Vec<(String, PathBuf)> = match engine {
        "faster-whisper" => folders(&folder().join(engine)).into_iter().filter(|p| is_whisper(p)).map(|p| (name(&p), p)).collect(),
        "vosk" => vosk_folders().iter().flat_map(|d| folders(d)).filter(|p| is_vosk(p)).map(|p| (name(&p), p)).collect(),
        "piper" => piper_folders().iter().flat_map(|d| listing(d)).filter(|p| p.extension().is_some_and(|e| e == "onnx") && p.with_extension("onnx.json").is_file())
            .map(|p| (name(&p.with_extension("")), p)).collect(),
        _ => listing(&folder().join("ggml")).into_iter()
            .filter_map(|p| Some((name(&p).strip_prefix("ggml-")?.strip_suffix(".bin")?.to_string(), p))).filter(|(id, _)| !id.contains("silero")).collect(),
    };
    found.into_iter().filter(|(id, _)| !known(id) && !id.ends_with(".part")).collect()
}

/// Downloads with the system's curl. An interrupted download continues where it stopped.
fn fetch(url: &str, target: &Path, each: &mut dyn FnMut(u64)) -> Result<(), String> {
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}. Set ARCX_MODELS to a folder with enough space.", dir.display()))?;
    }
    if target.is_file() { return Ok(()); }
    let part = with_suffix(target, ".download");
    let child = command(&curl()?)
        .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "20", "--speed-limit", "500", "--speed-time", "60"])
        .args(["--retry", "3", "-C", "-", "-A", "ArcX/0.1", "-o"]).arg(&part).args(["--url", url])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("Could not start curl: {e}"))?;
    let mut child = crate::process::Running(child);
    let status = loop {
        if let Some(s) = child.0.try_wait().map_err(|e| format!("The download did not finish: {e}"))? { break s; }
        each(size(&part));
        std::thread::sleep(Duration::from_millis(200));
    };
    if !status.success() {
        let mut why = String::new();
        if let Some(mut e) = child.0.stderr.take() { let _ = std::io::Read::read_to_string(&mut e, &mut why); }
        let advice = if status.code() == Some(23) { "The disk may be full; set ARCX_MODELS to a folder with more space." } else { "Check the internet connection and try again; it will continue where it stopped." };
        return Err(format!("The download from {url} failed: {}. {advice}", why.trim().trim_start_matches("curl: ").trim_end_matches('.')));
    }
    std::fs::rename(&part, target).map_err(|e| format!("Could not save {}: {e}", target.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_consistent() {
        for list in [WHISPER, GGML, VOSK, PIPER] {
            for (i, m) in list.iter().enumerate() {
                assert!(m.megabytes > 20 && !m.about.is_empty() && !m.about.ends_with('.'), "{}", m.id);
                assert!(!list[..i].iter().any(|o| o.id == m.id), "{} twice", m.id);
                if let Kind::Vosk { md5, .. } = m.kind { assert_eq!(md5.len(), 32, "{}", m.id); }
            }
        }
        for list in [WHISPER, GGML, VOSK] { assert_eq!(list.iter().filter(|m| m.recommended).count(), 1); }
    }

    /// Fetches a small text file, not a model.
    #[test]
    #[ignore = "needs the network"]
    fn downloads_a_file_and_explains_a_missing_one() {
        let target = Temp::new("md").unwrap();
        fetch("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/README.md", &target.0, &mut |_| {}).unwrap();
        assert!(std::fs::read_to_string(&target.0).unwrap().contains("whisper"));
        let none = Temp::new("md").unwrap();
        let e = fetch("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/none.md", &none.0, &mut |_| {}).unwrap_err();
        assert!(e.contains("404"), "{e}");
    }
}
