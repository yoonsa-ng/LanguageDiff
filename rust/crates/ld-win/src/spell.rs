//! Whether a word is a real word in a language, from Windows' own spell checker (offline; the dictionaries that
//! come with Windows). Used to keep made-up words and misspellings ("herro", "wasnt") out of the phrase recap.

use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Globalization::{ISpellChecker, ISpellCheckerFactory, ISpellingError, SpellCheckerFactory};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};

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

/// This thread's checkers, one per language (COM objects stay on the thread that made them; None when Windows has
/// no dictionary for it), and whether this thread started COM for them, to end it after them.
#[derive(Default)]
struct Checkers {
    com_started: bool,
    by_lang: HashMap<String, Option<ISpellChecker>>,
}

impl Drop for Checkers {
    fn drop(&mut self) {
        self.by_lang.clear();
        if self.com_started {
            unsafe { CoUninitialize() };
        }
    }
}

thread_local! {
    static CHECKERS: RefCell<Checkers> = RefCell::new(Checkers::default());
}

fn checker(lang: &str) -> Option<ISpellChecker> {
    CHECKERS.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(found) = c.by_lang.get(lang) {
            return found.clone();
        }
        if !c.com_started {
            // S_OK or S_FALSE: this thread now has COM (once) and ends it when the thread ends; another mode
            // already set on this thread works too, but is not ours to end
            c.com_started = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        }
        let made = (|| unsafe {
            let t = tag(lang)?;
            let f: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let h = HSTRING::from(t);
            if !f.IsSupported(PCWSTR(h.as_ptr())).ok()?.as_bool() {
                return None;
            }
            f.CreateSpellChecker(PCWSTR(h.as_ptr())).ok()
        })();
        c.by_lang.insert(lang.to_string(), made.clone());
        made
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
