"""Languages the app can translate into, and the scripts it can read in chat.

TARGETS: the language shown in the overlay. Codes per translation service (None = that service can't
translate into it; the next one in the chain is used).
READ: groups of chat languages, one OCR reading model each. Latin is always read; each extra group adds a second
reading pass on low-confidence text (more CPU per chat line, so only tick what you see in your games)."""

TARGETS = {
    # code: (name, DeepL, Azure, Google)
    "en": ("English", "EN-US", "en", "en"),
    "es": ("Spanish", "ES", "es", "es"),
    "pt": ("Portuguese (Brazil)", "PT-BR", "pt", "pt"),
    "fr": ("French", "FR", "fr", "fr"),
    "de": ("German", "DE", "de", "de"),
    "it": ("Italian", "IT", "it", "it"),
    "pl": ("Polish", "PL", "pl", "pl"),
    "tr": ("Turkish", "TR", "tr", "tr"),
    "ru": ("Russian", "RU", "ru", "ru"),
    "ko": ("Korean", "KO", "ko", "ko"),
    "ja": ("Japanese", "JA", "ja", "ja"),
    "zh-Hans": ("Chinese (Simplified)", "ZH-HANS", "zh-Hans", "zh-CN"),
    "zh-Hant": ("Chinese (Traditional)", "ZH-HANT", "zh-Hant", "zh-TW"),
    "vi": ("Vietnamese", None, "vi", "vi"),
}

READ = {
    # key: (label, available now)
    "latin": ("Latin alphabet: English, Spanish, Portuguese, French, German, Italian, Polish, Turkish, Vietnamese…",
              True),
    "korean": ("Korean", True),
    "cjk": ("Chinese and Japanese", True),
    "cyrillic": ("Russian and other Cyrillic", True),
}


def target_name(code):
    return TARGETS.get(code, (code,))[0]


def service_code(code, service):
    """The code a service uses for target language `code`, or None if it doesn't offer it."""
    row = TARGETS.get(code)
    if not row:
        return None
    return {"deepl": row[1], "azure": row[2], "google": row[3]}.get(service)
