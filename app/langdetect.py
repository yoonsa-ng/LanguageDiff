"""Which language is a chat message in? Short, slangy game chat defeats general detectors, so:
1. the writing system decides Korean, Japanese, Chinese and Cyrillic outright;
2. Spanish uses the slang-aware check in translate.is_spanish (tuned on LAN chat);
3. other Latin-script languages need a confident py3langid result (~4 MB model);
4. everything else ("gg", "lol", "ff 15", "why u flash") is treated as gaming English.
Returns (code, sure). sure=False: let the translation service detect the language itself."""
import re

_HANGUL = re.compile(r"[가-힯ᄀ-ᇿ㄰-㆏]")
_KANA = re.compile(r"[぀-ヿㇰ-ㇿｦ-ﾟ]")
_HAN = re.compile(r"[一-鿿㐀-䶿]")
_CYR = re.compile(r"[Ѐ-ӿ]")
_LATIN = re.compile(r"[A-Za-zÀ-ÖØ-öø-ÿĀ-ž]")
LATIN_LANGS = ["en", "es", "pt", "fr", "de", "it", "pl", "tr", "vi", "nl", "ro", "cs", "hu"]

_ident = None


def _identifier():
    global _ident
    if _ident is None:
        from py3langid.langid import _load_identifier
        _ident = _load_identifier(norm_probs=True, langs=LATIN_LANGS)
    return _ident


# words only Brazilian Portuguese chat uses (the shorthand, and "não"/"você" spelt with or without accents)
_PT_MARK = {"vc", "vcs", "vlw", "tmj", "blz", "nao", "não", "voce", "você", "vocês", "tbm", "mlk", "krl", "pqp",
            "agr", "dnv", "pfv", "pfvr", "cmg", "ctz", "ngm", "msm", "obrigado", "valeu", "fdp", "slk", "também",
            "muito", "jogo", "ganhar", "perder", "obg"}
_PT_LAUGH = re.compile(r"(?<![a-z])k{4,}(?![a-z])", re.I)       # "kkkk": a Brazilian laugh


def detect(text):
    counts = {k: len(rx.findall(text)) for k, rx in
              (("ko", _HANGUL), ("ja", _KANA), ("zh", _HAN), ("ru", _CYR), ("latin", _LATIN))}
    if counts["ja"]:
        return "ja", True                    # kana only appears in Japanese (kanji alone could be Chinese)
    for code in ("ko", "zh", "ru"):
        if counts[code] and counts[code] >= 0.3 * counts["latin"]:
            return code, code in ("ko", "zh")   # Cyrillic: Russian or Ukrainian etc., let the service tell
    from .translate import is_spanish
    words = re.findall(r"[^\W\d_]{2,}", text)
    if any(w.lower() in _PT_MARK for w in words) or _PT_LAUGH.search(text):
        return "pt", True             # Brazilian chat shorthand ("vc", "vlw", "blz") is never Spanish
    lang, p = _identifier().classify(text.lower()) if len(words) >= 2 else ("en", 0.0)
    if lang not in ("en", "es") and p >= 0.9:
        return lang, True             # clearly another language ("merci beaucoup les gars")
    if is_spanish(text):
        return "es", True
    if lang != "en" and p >= 0.6:
        return lang, False
    return "en", True


def base(code):
    """'zh-Hans' -> 'zh', 'pt' -> 'pt'"""
    return code.split("-")[0].lower()
