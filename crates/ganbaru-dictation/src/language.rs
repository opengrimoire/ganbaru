//! The speech models of TinyASR and the languages each of them hears.
//!
//! One model comes with the app. The app downloads the others when a person adds a language, from
//! one published revision, so the digest of every download is known here.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Where the published revision keeps its models.
const SOURCE: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models";

/// One speech model.
#[derive(Debug, PartialEq, Eq)]
pub struct SpeechModel {
    /// Name of the published file, without its extension.
    pub name: &'static str,
    /// SHA-256 digest of the compressed file.
    pub download_sha256: &'static str,
    pub download_bytes: u64,
    /// Size of the model after it is unpacked.
    pub bytes: u64,
    languages: &'static [Spoken],
}

impl SpeechModel {
    /// The model that every installation includes.
    pub fn included() -> &'static Self {
        &MODELS[0]
    }

    /// Every model, the included one first.
    pub fn all() -> impl Iterator<Item = &'static Self> {
        MODELS.iter()
    }

    /// Whether the app includes the model, so nobody downloads it.
    pub fn is_included(&self) -> bool {
        self == Self::included()
    }

    /// Name of the unpacked model file.
    pub fn file(&self) -> String {
        format!("{}.tzf", self.name)
    }

    /// A model that is not published, for tests of downloads.
    #[cfg(all(test, feature = "downloads"))]
    pub(crate) fn for_test(
        download_sha256: String,
        download_bytes: u64,
        bytes: u64,
    ) -> &'static Self {
        Box::leak(Box::new(Self {
            name: "test",
            download_sha256: download_sha256.leak(),
            download_bytes,
            bytes,
            languages: &[],
        }))
    }

    /// Address of the compressed model.
    pub fn url(&self) -> String {
        format!("{SOURCE}/{}.tzf.gz", self.name)
    }
}

/// How one language is named by the app, by its speech model, and by the language detector.
#[derive(Debug, PartialEq, Eq)]
struct Spoken {
    code: &'static str,
    #[cfg_attr(not(feature = "engine"), allow(dead_code))]
    in_model: &'static str,
    #[cfg_attr(not(feature = "engine"), allow(dead_code))]
    in_detector: &'static str,
}

impl Spoken {
    const fn new(code: &'static str, in_model: &'static str, in_detector: &'static str) -> Self {
        Self {
            code,
            in_model,
            in_detector,
        }
    }

    const fn same(code: &'static str) -> Self {
        Self::new(code, code, code)
    }
}

/// A language the recognizer hears, written in one script. Its text form is the BCP 47 tag.
#[derive(Clone, Copy)]
pub struct Language {
    model: &'static SpeechModel,
    spoken: &'static Spoken,
}

impl Language {
    /// English, which every installation hears.
    pub const ENGLISH: Self = Self {
        model: &MODELS[0],
        spoken: &MODELS[0].languages[0],
    };

    /// Every language, the ones that every installation hears first.
    pub fn all() -> impl Iterator<Item = Self> {
        MODELS.iter().flat_map(Self::of)
    }

    /// The languages that one model hears.
    pub fn of(model: &'static SpeechModel) -> impl Iterator<Item = Self> {
        model
            .languages
            .iter()
            .map(move |spoken| Self { model, spoken })
    }

    /// The BCP 47 tag.
    pub fn code(self) -> &'static str {
        self.spoken.code
    }

    /// The language with this BCP 47 tag.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::all().find(|language| language.code() == code)
    }

    /// The model that hears the language.
    pub fn model(self) -> &'static SpeechModel {
        self.model
    }

    /// The code the model names the language with.
    #[cfg(feature = "engine")]
    pub(crate) fn in_model(self) -> &'static str {
        self.spoken.in_model
    }

    /// The code the detector names the language with. Two scripts of one language share it.
    #[cfg(feature = "engine")]
    pub(crate) fn in_detector(self) -> &'static str {
        self.spoken.in_detector
    }
}

/// Languages are equal when their tags are, which are unique.
impl PartialEq for Language {
    fn eq(&self, other: &Self) -> bool {
        self.code() == other.code()
    }
}

impl Eq for Language {}

impl std::fmt::Debug for Language {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.code())
    }
}

impl Serialize for Language {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

impl<'de> Deserialize<'de> for Language {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let code = String::deserialize(deserializer)?;
        Self::from_code(&code)
            .ok_or_else(|| serde::de::Error::custom(format!("no model hears the language {code}")))
    }
}

/// Every model, the included one first. Two models that hear one language are not both listed for
/// it.
static MODELS: [SpeechModel; 37] = [
    SpeechModel {
        name: "en-es-it-pt",
        download_sha256: "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20",
        download_bytes: 32_201_841,
        bytes: 36_923_569,
        languages: &[
            Spoken::same("en"),
            Spoken::same("es"),
            Spoken::same("it"),
            Spoken::same("pt"),
        ],
    },
    SpeechModel {
        name: "fr-de",
        download_sha256: "bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226",
        download_bytes: 32_274_593,
        bytes: 37_013_290,
        languages: &[Spoken::same("fr"), Spoken::same("de")],
    },
    SpeechModel {
        name: "ar",
        download_sha256: "ab77dcb6a17fd2b4b0d0ecf1534f6b1147ab28dbabcd6e5a4c4340bdd5eeb4e3",
        download_bytes: 31_288_180,
        bytes: 47_732_701,
        languages: &[Spoken::same("ar")],
    },
    SpeechModel {
        name: "hi-mr-ur",
        download_sha256: "e3e961db0dfb0fc7508b70015280a1e7aae97d5a458840ca08b7d475e59a94ed",
        download_bytes: 31_845_582,
        bytes: 42_916_681,
        languages: &[Spoken::same("hi"), Spoken::same("mr"), Spoken::same("ur")],
    },
    SpeechModel {
        name: "id-ms",
        download_sha256: "5f4dc3a9a59b4ffbac3dfcef3cbd487c1859cb3967f38c1400e7a85230ae7eac",
        download_bytes: 31_307_736,
        bytes: 37_020_915,
        languages: &[Spoken::same("id"), Spoken::same("ms")],
    },
    SpeechModel {
        name: "pl-cs-sk",
        download_sha256: "66ecf9a7b787e9dc77e8b1eb56357e38f309101ea8c531825b34961f8da891fd",
        download_bytes: 31_813_763,
        bytes: 39_697_123,
        languages: &[Spoken::same("pl"), Spoken::same("cs"), Spoken::same("sk")],
    },
    SpeechModel {
        name: "tr-az",
        download_sha256: "8c24de3262e4615cb0734a32be7ebf9e48eaddf60d9a9bfd4f95d16bb0691a78",
        download_bytes: 31_313_496,
        bytes: 37_020_527,
        languages: &[Spoken::same("tr"), Spoken::same("az")],
    },
    SpeechModel {
        name: "en-ru-uk",
        download_sha256: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
        download_bytes: 33_400_935,
        bytes: 38_257_705,
        languages: &[Spoken::same("ru"), Spoken::same("uk")],
    },
    SpeechModel {
        name: "nl-sv-no-da-is-af",
        download_sha256: "f3953e13b986071c11fc333ae6d9ca973fc0a67e9364fb5203e4ac7082e8d234",
        download_bytes: 38_278_216,
        bytes: 42_774_575,
        languages: &[
            Spoken::same("nl"),
            Spoken::same("sv"),
            Spoken::new("nb", "no-Bokmål", "no"),
            Spoken::new("nn", "no-Nynorsk", "no"),
            Spoken::same("da"),
            Spoken::same("is"),
            Spoken::same("af"),
        ],
    },
    SpeechModel {
        name: "ro-sq",
        download_sha256: "3ded1e7a2330cf38ebabbf1521d90f91ab6f3c32fbf01be009910fc190546d91",
        download_bytes: 36_809_390,
        bytes: 41_175_750,
        languages: &[Spoken::same("ro"), Spoken::same("sq")],
    },
    SpeechModel {
        name: "hu-fi-et",
        download_sha256: "1a9748a89206e1dd0d34111d36e9c26e6ce81118da9258287601adcaaebca353",
        download_bytes: 37_774_766,
        bytes: 42_240_304,
        languages: &[Spoken::same("hu"), Spoken::same("fi"), Spoken::same("et")],
    },
    SpeechModel {
        name: "lt-lv",
        download_sha256: "908d833e27a77289c20ff114b9567e45836d33eb7b79af037df649906b7d6991",
        download_bytes: 36_807_639,
        bytes: 41_175_992,
        languages: &[Spoken::same("lt"), Spoken::same("lv")],
    },
    SpeechModel {
        name: "bg-sr-hr-bs-sl-mk",
        download_sha256: "5a0818f88129b4ca15a6e5684901329a056661d9b8b8025d69ac8bb242d9d189",
        download_bytes: 36_792_910,
        bytes: 41_178_617,
        languages: &[
            Spoken::same("bg"),
            Spoken::new("sr-Cyrl", "sr", "sr"),
            Spoken::new("sr-Latn", "sr_latn", "sr"),
            Spoken::same("hr"),
            Spoken::same("bs"),
            Spoken::same("sl"),
            Spoken::same("mk"),
        ],
    },
    SpeechModel {
        name: "be",
        download_sha256: "550c75a2e67f7d9a8f9a294a30d174ea3d4e6823035ce7905581f034c406f744",
        download_bytes: 36_771_925,
        bytes: 41_182_431,
        languages: &[Spoken::same("be")],
    },
    SpeechModel {
        name: "el",
        download_sha256: "d3f8672c1908d2bcc34c92ee33b32ea89deea0c0e94559b923d5b4a7f3cc2361",
        download_bytes: 35_845_004,
        bytes: 40_113_843,
        languages: &[Spoken::same("el")],
    },
    SpeechModel {
        name: "he",
        download_sha256: "dcda824d137c690816796803af6dfccaab82beb3a1d9387e446803b12aa2d365",
        download_bytes: 37_799_563,
        bytes: 42_249_722,
        languages: &[Spoken::same("he")],
    },
    SpeechModel {
        name: "fa",
        download_sha256: "88dce8f9af55e337f325834222808017fe5764a35e5a8ac52375b4779808e71f",
        download_bytes: 35_815_690,
        bytes: 40_114_515,
        languages: &[Spoken::same("fa")],
    },
    SpeechModel {
        name: "kk-ky",
        download_sha256: "9af0bc3bb49824d7c5e02a9f81118b19d5d8984af75479a8ab18e8e0ccc7bd12",
        download_bytes: 37_766_858,
        bytes: 42_249_763,
        languages: &[Spoken::same("kk"), Spoken::same("ky")],
    },
    SpeechModel {
        name: "tg",
        download_sha256: "362f72d70df36b7c7dfeb78b440165d2c3035468dcb39eed0997aa371ebe2f69",
        download_bytes: 36_742_394,
        bytes: 41_182_427,
        languages: &[Spoken::same("tg")],
    },
    SpeechModel {
        name: "tk",
        download_sha256: "17c8a03f92f6a80f3d20536fea81b685b8fe801f7b2226c767cf0f27fb27c967",
        download_bytes: 36_778_359,
        bytes: 41_178_490,
        languages: &[Spoken::same("tk")],
    },
    SpeechModel {
        name: "tt-ba",
        download_sha256: "3417ec872ce7cd9fff0935534a01d788d05b66d5c3e1b6c84f2b46d020442052",
        download_bytes: 37_754_681,
        bytes: 42_248_672,
        languages: &[Spoken::same("tt"), Spoken::same("ba")],
    },
    SpeechModel {
        name: "uz",
        download_sha256: "28593eb4d94907077162a508c3953913e25ee1ae7e1c49888812e86e4a955546",
        download_bytes: 34_192_838,
        bytes: 39_151_265,
        languages: &[
            Spoken::new("uz-Latn", "uz-Latn", "uz"),
            Spoken::new("uz-Cyrl", "uz-Cyrl", "uz"),
        ],
    },
    SpeechModel {
        name: "mn",
        download_sha256: "4ad0c074a4996f2e7de27a96504b5967fb53dc218b1c701c7c7b34d87f50f295",
        download_bytes: 36_715_471,
        bytes: 41_184_009,
        languages: &[Spoken::same("mn")],
    },
    SpeechModel {
        name: "ka-hy",
        download_sha256: "28977ea8f4dae34968e1bc8f717dc8c34773fdbad97e5991c4fa369e22e5d73b",
        download_bytes: 36_813_389,
        bytes: 41_183_471,
        languages: &[Spoken::same("ka"), Spoken::same("hy")],
    },
    SpeechModel {
        name: "ku",
        download_sha256: "142e1985f19571e75761fecd7d40d27d67f6c21090e4245cdebbb28205b08ae8",
        download_bytes: 36_787_158,
        bytes: 41_178_347,
        languages: &[
            Spoken::new("kmr", "ku-Kurmanji", "ku-Kurmanji"),
            Spoken::new("ckb", "ku-Sorani", "ku-Sorani"),
        ],
    },
    SpeechModel {
        name: "bn",
        download_sha256: "acf676cdf33b97072f83224a5af7af105f1a4d86d7e448b6a4afc5d387cba791",
        download_bytes: 35_834_382,
        bytes: 40_115_488,
        languages: &[Spoken::same("bn")],
    },
    SpeechModel {
        name: "gu-bn-pa-si-or-as",
        download_sha256: "5199fb8981ed019731d7baa1b078043607814b9c10ee76f0ef741a4583d9c83d",
        download_bytes: 38_290_793,
        bytes: 42_788_832,
        languages: &[
            Spoken::same("gu"),
            Spoken::same("pa"),
            Spoken::same("si"),
            Spoken::same("or"),
            Spoken::same("as"),
        ],
    },
    SpeechModel {
        name: "ta-te-kn-ml",
        download_sha256: "650a602c38c3472f0edc7aed79419fa059dc1b8887dc2e49e2333503add04853",
        download_bytes: 38_749_394,
        bytes: 43_324_246,
        languages: &[
            Spoken::same("ta"),
            Spoken::same("te"),
            Spoken::same("kn"),
            Spoken::same("ml"),
        ],
    },
    SpeechModel {
        name: "en-km",
        download_sha256: "3c967ecf85208ef859f8610084df306b844f01a82f072aeda1413f960774d590",
        download_bytes: 30_127_841,
        bytes: 34_618_350,
        languages: &[Spoken::same("km")],
    },
    SpeechModel {
        name: "my",
        download_sha256: "d0deec7b8c745e5f66424c3b98e745d300b0c5f881372a040216dfcbdffda7ce",
        download_bytes: 35_838_550,
        bytes: 40_117_529,
        languages: &[Spoken::same("my")],
    },
    SpeechModel {
        name: "th-lo",
        download_sha256: "0293cfe94a3a344c308365e348570427d6436f7bcc737da961d69eedc4c2b7d8",
        download_bytes: 36_804_870,
        bytes: 41_183_271,
        languages: &[Spoken::same("th"), Spoken::same("lo")],
    },
    SpeechModel {
        name: "vi",
        download_sha256: "57435cb0ccc03aabd571b15fe550dcb5474f7abc75d4e7f541aaa7d5cf6d25fe",
        download_bytes: 36_794_068,
        bytes: 41_179_177,
        languages: &[Spoken::same("vi")],
    },
    SpeechModel {
        name: "zh",
        download_sha256: "533cd1ccf30fc6f4e0308dfa81f80f0323bacc51a927c1850a24e7a8e176bb59",
        download_bytes: 37_248_428,
        bytes: 49_852_403,
        languages: &[Spoken::new("zh-Hans", "zh-Hans", "zh")],
    },
    SpeechModel {
        name: "yue",
        download_sha256: "8e7cce5aed5c546930259bb7f0eb5073b72194c2a403775b5b30e00c32fec29e",
        download_bytes: 39_728_127,
        bytes: 44_359_429,
        languages: &[Spoken::same("yue")],
    },
    SpeechModel {
        name: "ja",
        download_sha256: "a45ae9ceefd835f445129186d305162ee40a2c7603b2c8bd762e4a51cbb303d7",
        download_bytes: 38_764_152,
        bytes: 43_302_166,
        languages: &[Spoken::same("ja")],
    },
    SpeechModel {
        name: "ko",
        download_sha256: "90628502ceb88b0d06f7d47a0d01f2a2c5be7ff5df940050c8a58837396a24f0",
        download_bytes: 37_771_646,
        bytes: 42_241_406,
        languages: &[Spoken::same("ko")],
    },
    SpeechModel {
        name: "am",
        download_sha256: "51a75b6df8bdc1b1d220015c5a9849499dfe63b8e1c59b7e9d4fa5777f6bb827",
        download_bytes: 36_730_123,
        bytes: 41_182_851,
        languages: &[Spoken::same("am")],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_language_is_found_by_its_unique_tag() {
        let mut seen = HashSet::new();
        for language in Language::all() {
            assert!(seen.insert(language.code()), "{language:?} is listed twice");
            assert_eq!(Language::from_code(language.code()), Some(language));
        }
        assert_eq!(Language::from_code("ca"), None);
        assert_eq!(Language::from_code(""), None);
    }

    #[test]
    fn the_included_model_hears_english_and_needs_no_download() {
        let included: Vec<&str> = Language::of(SpeechModel::included())
            .map(Language::code)
            .collect();
        assert_eq!(included, ["en", "es", "it", "pt"]);
        assert!(Language::ENGLISH.model().is_included());
        let french = Language::from_code("fr").expect("is listed");
        assert!(!french.model().is_included());
        assert!(french.model().url().ends_with("/models/fr-de.tzf.gz"));
    }

    #[test]
    fn every_download_is_pinned_and_bounded() {
        for model in &MODELS {
            assert_eq!(model.download_sha256.len(), 64, "{}", model.name);
            assert!(model.download_sha256.bytes().all(|c| c.is_ascii_hexdigit()));
            assert!(model.download_bytes < model.bytes, "{}", model.name);
            assert!(model.bytes < 64 * 1024 * 1024, "{}", model.name);
        }
    }

    #[test]
    fn a_language_travels_as_its_tag() {
        let kurdish = Language::from_code("ckb").expect("is listed");
        assert_eq!(serde_json::to_value(kurdish).expect("writes"), "ckb");
        assert_eq!(
            serde_json::from_value::<Language>("ckb".into()).expect("reads"),
            kurdish
        );
        assert!(serde_json::from_value::<Language>("xx".into()).is_err());
    }
}
