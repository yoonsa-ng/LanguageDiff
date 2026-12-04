pub struct TargetLang {
    pub code: &'static str,
    pub name: &'static str,
    pub deepl: Option<&'static str>,
    pub azure: Option<&'static str>,
    pub google: Option<&'static str>,
}

pub const TARGETS: &[TargetLang] = &[
    TargetLang { code: "en", name: "English", deepl: Some("EN-US"), azure: Some("en"), google: Some("en") },
    TargetLang { code: "es", name: "Spanish", deepl: Some("ES"), azure: Some("es"), google: Some("es") },
    TargetLang { code: "pt", name: "Portuguese (Brazil)", deepl: Some("PT-BR"), azure: Some("pt"), google: Some("pt") },
    TargetLang { code: "fr", name: "French", deepl: Some("FR"), azure: Some("fr"), google: Some("fr") },
    TargetLang { code: "de", name: "German", deepl: Some("DE"), azure: Some("de"), google: Some("de") },
    TargetLang { code: "it", name: "Italian", deepl: Some("IT"), azure: Some("it"), google: Some("it") },
    TargetLang { code: "pl", name: "Polish", deepl: Some("PL"), azure: Some("pl"), google: Some("pl") },
    TargetLang { code: "tr", name: "Turkish", deepl: Some("TR"), azure: Some("tr"), google: Some("tr") },
    TargetLang { code: "ru", name: "Russian", deepl: Some("RU"), azure: Some("ru"), google: Some("ru") },
    TargetLang { code: "ko", name: "Korean", deepl: Some("KO"), azure: Some("ko"), google: Some("ko") },
    TargetLang { code: "ja", name: "Japanese", deepl: Some("JA"), azure: Some("ja"), google: Some("ja") },
    TargetLang { code: "zh-Hans", name: "Chinese (Simplified)", deepl: Some("ZH-HANS"), azure: Some("zh-Hans"), google: Some("zh-CN") },
    TargetLang { code: "zh-Hant", name: "Chinese (Traditional)", deepl: Some("ZH-HANT"), azure: Some("zh-Hant"), google: Some("zh-TW") },
    TargetLang { code: "vi", name: "Vietnamese", deepl: None, azure: Some("vi"), google: Some("vi") },
];

pub struct ReadScript {
    pub key: &'static str,
    pub label: &'static str,
    pub available: bool,
}

pub const READ: &[ReadScript] = &[
    ReadScript {
        key: "latin",
        label: "Latin alphabet: English, Spanish, Portuguese, French, German, Italian, Polish, Turkish, Vietnamese…",
        available: true,
    },
    ReadScript { key: "korean", label: "Korean", available: true },
    ReadScript { key: "cjk", label: "Chinese and Japanese", available: true },
    ReadScript { key: "cyrillic", label: "Russian and other Cyrillic", available: true },
];

pub fn target_name(code: &str) -> &str {
    TARGETS
        .iter()
        .find(|t| t.code == code)
        .map(|t| t.name)
        .unwrap_or(code)
}

pub fn service_code(code: &str, service: &str) -> Option<&'static str> {
    let row = TARGETS.iter().find(|t| t.code == code)?;
    match service {
        "deepl" => row.deepl,
        "azure" => row.azure,
        "google" => row.google,
        _ => None,
    }
}
