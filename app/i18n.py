"""The app's own language (settings window, tray menu, overlay status). Not the chat language.

t("English text", name=value) returns the text in the chosen language (app/i18n_strings.py), or the English
text when there is no translation yet. "auto" follows the Windows display language."""
import ctypes

UI_LANGUAGES = {   # code: name shown in its own language
    "en": "English",
    "ko": "한국어",
    "es": "Español",
    "pt": "Português (Brasil)",
    "ja": "日本語",
    "zh": "简体中文",
}
_lang = "en"


def system_language():
    try:
        lcid = ctypes.windll.kernel32.GetUserDefaultUILanguage() & 0x3FF   # primary language id
    except Exception:
        return "en"
    return {0x12: "ko", 0x0A: "es", 0x16: "pt", 0x11: "ja", 0x04: "zh"}.get(lcid, "en")


def set_language(code):
    global _lang
    _lang = system_language() if code in (None, "", "auto") else (code if code in UI_LANGUAGES else "en")
    return _lang


def current():
    return _lang


def t(text, **kw):
    if _lang != "en":
        from .i18n_strings import STRINGS
        text = STRINGS.get(_lang, {}).get(text, text)
    return text.format(**kw) if kw else text
