//! Whether a word is a real word in a language, from Windows' own spell checker (offline; the dictionaries that
//! come with Windows). Used to keep made-up words and misspellings ("herro", "wasnt") out of the phrase recap.

use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Globalization::{ISpellChecker, ISpellCheckerFactory, ISpellingError, SpellCheckerFactory};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

/// The language tags Windows' dictionaries go by, for the app's language codes.
fn tag(lang: &str) -> Option<&'static str> {
    Some(match lang {
        "en" => "en-US",
        "es" => "es-ES",
        "pt" => "pt-BR",
        "fr" => "fr-FR",
        "de" => "de-DE",
        "it" => "it-IT",
        "pl" => "pl-PL",
        "tr" => "tr-TR",
        "ru" => "ru-RU",
        "nl" => "nl-NL",
        _ => return None,
    })
}

thread_local! {
    // one checker per language on this thread (COM objects stay on the thread that made them); None when Windows
    // has no dictionary for it
    static CHECKERS: RefCell<HashMap<String, Option<ISpellChecker>>> = RefCell::new(HashMap::new());
}

fn checker(lang: &str) -> Option<ISpellChecker> {
    CHECKERS.with(|c| {
        c.borrow_mut()
            .entry(lang.to_string())
            .or_insert_with(|| unsafe {
                let t = tag(lang)?;
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let f: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
                let h = HSTRING::from(t);
                if !f.IsSupported(PCWSTR(h.as_ptr())).ok()?.as_bool() {
                    return None;
                }
                f.CreateSpellChecker(PCWSTR(h.as_ptr())).ok()
            })
            .clone()
    })
}

/// Some(true) for a word the dictionary knows, Some(false) for one it doesn't, None when there is no dictionary
/// for the language (the caller then keeps the word).
pub fn is_word(word: &str, lang: &str) -> Option<bool> {
    let sc = checker(lang)?;
    unsafe {
        let h = HSTRING::from(word);
        let errors = sc.Check(PCWSTR(h.as_ptr())).ok()?;
        let mut first: Option<ISpellingError> = None;
        let hr = errors.Next(&mut first);
        Some(!(hr.is_ok() && first.is_some()))
    }
}
