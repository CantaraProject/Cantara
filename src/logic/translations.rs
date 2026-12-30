//! The languages of the user interface: which there are, which one is spoken,
//! and the texts of all but two of them.
//!
//! English and German are written side by side in `locales/`, where every new
//! text begins. Every other language is a file of its own in `translations/`,
//! named by its code, and adding a file is all it takes: `build.rs` compiles
//! in whatever is there.
//!
//! They are not in `locales/` because `rust_i18n::i18n!` turns every text into
//! a line of code, and thirty languages of them into tens of thousands. Here a
//! language is one string that is read when somebody first uses it.

use dioxus::prelude::*;
use rust_i18n::Backend;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

type Texts = HashMap<String, String>;

/// One file of `translations/`.
pub struct Translation {
    code: &'static str,
    /// What the language calls itself.
    name: &'static str,
    texts: LazyLock<Texts>,
}

include!(concat!(env!("OUT_DIR"), "/translations_data.rs"));

fn read(json: &str) -> Texts {
    serde_json::from_str(json).unwrap_or_else(|error| {
        // `build.rs` wrote it. Without it the program speaks English.
        log::error!("a translation cannot be read: {error}");
        Texts::new()
    })
}

/// The languages written in `locales/`.
const WRITTEN_SIDE_BY_SIDE: [(&str, &str); 2] = [("en", "English"), ("de", "Deutsch")];

/// Spoken where the system asks for a language Cantara has no texts in.
const FALLBACK: &str = "en";

/// Every language of the user interface as its code and its own name, sorted
/// by the name.
pub fn languages() -> Vec<(&'static str, &'static str)> {
    let mut languages: Vec<_> = WRITTEN_SIDE_BY_SIDE
        .into_iter()
        .chain(
            TRANSLATIONS
                .iter()
                .map(|language| (language.code, language.name)),
        )
        .collect();
    languages.sort_by_key(|(_, name)| name.to_lowercase());
    languages
}

/// The code of the language to speak for a locale of the system, such as
/// `de-DE`, `pt_BR.UTF-8` or `zh-Hant-HK`.
pub fn language_for(locale: &str) -> &'static str {
    let locale = locale
        .split(['.', '@'])
        .next()
        .unwrap_or_default()
        .replace('_', "-")
        .to_lowercase();
    let mut subtags = locale.split('-');
    let code = match subtags.next().unwrap_or_default() {
        // The script decides, and where it is not named, the region does.
        "zh" => {
            let rest: Vec<&str> = subtags.collect();
            let traditional = rest.contains(&"hant")
                || !rest.contains(&"hans")
                    && rest
                        .iter()
                        .any(|region| ["tw", "hk", "mo"].contains(region));
            if traditional { "zh-Hant" } else { "zh-Hans" }
        }
        // As above. Punjabi is written in two scripts, and `pnb` is that of
        // Pakistan under a code of its own.
        "pa" => {
            let rest: Vec<&str> = subtags.collect();
            let arabic = rest.contains(&"arab") || !rest.contains(&"guru") && rest.contains(&"pk");
            if arabic { "pa-Arab" } else { "pa-Guru" }
        }
        "pnb" => "pa-Arab",
        "no" | "nn" => "nb",
        "kmr" => "ku",
        "tl" => "fil",
        // Codes that were replaced long ago and are still given by Java.
        "iw" => "he",
        "in" => "id",
        other => other,
    };
    languages()
        .into_iter()
        .map(|(known, _)| known)
        .find(|known| *known == code)
        .unwrap_or(FALLBACK)
}

/// The language to speak: the one chosen in the settings, or that of the
/// system where none is chosen, or one this version does not have.
pub fn language_to_speak(chosen: Option<&str>) -> &'static str {
    chosen
        .and_then(|chosen| {
            languages()
                .into_iter()
                .map(|(code, _)| code)
                .find(|code| *code == chosen)
        })
        .unwrap_or_else(|| language_for(&sys_locale::get_locale().unwrap_or_default()))
}

/// Whether a language is written from right to left.
pub fn is_right_to_left(code: &str) -> bool {
    matches!(code, "ar" | "fa" | "he" | "pa-Arab" | "ur")
}

/// Whether the language that is spoken runs from right to left, and the page
/// with it. For whatever reads a place on the screen itself.
pub fn reads_right_to_left() -> bool {
    is_right_to_left(&rust_i18n::locale())
}

/// Counts the changes of the language. Everything that shows a text reads it,
/// see [`Translations::translate`].
static CHANGES: GlobalSignal<u32> = Signal::global(|| 0);

/// Speaks another language from now on, in every window.
pub fn speak(chosen: Option<&str>) {
    rust_i18n::set_locale(language_to_speak(chosen));
    *CHANGES.write() += 1;
}

/// Has whatever is being drawn drawn again when the language changes.
fn follow_the_language() {
    // Texts are also asked for by threads and tests that draw nothing.
    if dioxus::core::Runtime::try_current().is_some() {
        let _ = CHANGES.try_read();
    }
}

/// Tells the page of this window its language and the direction of its text.
pub fn use_page_language() {
    use_effect(|| {
        follow_the_language();
        let code = rust_i18n::locale().to_string();
        let direction = if is_right_to_left(&code) {
            "rtl"
        } else {
            "ltr"
        };
        let _ = document::eval(&format!(
            "document.documentElement.lang = {}; document.documentElement.dir = {};",
            serde_json::json!(code),
            serde_json::json!(direction),
        ));
    });
}

/// The texts of `translations/`, given to `i18n!` in `main.rs`.
pub struct Translations;

impl Translations {
    fn of(locale: &str) -> Option<&'static Translation> {
        TRANSLATIONS.iter().find(|language| language.code == locale)
    }
}

impl Backend for Translations {
    fn available_locales(&self) -> Vec<Cow<'_, str>> {
        TRANSLATIONS
            .iter()
            .map(|language| Cow::Borrowed(language.code))
            .collect()
    }

    /// Asked before `locales/` is, for every text in every language. That
    /// makes it the one place where a component can be subscribed to the
    /// language without each `t!` having to.
    fn translate(&self, locale: &str, key: &str) -> Option<Cow<'_, str>> {
        follow_the_language();
        let text = Self::of(locale)?.texts.get(key)?;
        Some(Cow::Borrowed(text))
    }

    fn messages_for_locale(&self, locale: &str) -> Option<Vec<(Cow<'_, str>, Cow<'_, str>)>> {
        let texts = &Self::of(locale)?.texts;
        Some(
            texts
                .iter()
                .map(|(key, text)| (Cow::Borrowed(key.as_str()), Cow::Borrowed(text.as_str())))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn english() -> Vec<(String, String)> {
        crate::_RUST_I18N_BACKEND
            .messages_for_locale("en")
            .expect("English is there")
            .into_iter()
            .map(|(key, text)| (key.into_owned(), text.into_owned()))
            .collect()
    }

    /// What a text must keep as it is: what is filled in, the tags of HTML and
    /// the parts of a Handlebars template.
    fn fixed_parts(text: &str) -> Vec<String> {
        static PATTERN: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(r"%\{\w+\}|</?\w+>|\{\{[^}]*\}\}").expect("a valid pattern")
        });
        let mut parts: Vec<String> = PATTERN
            .find_iter(text)
            .map(|part| part.as_str().to_string())
            .collect();
        parts.sort();
        parts
    }

    /// A text that is missing is shown in English, and a placeholder that is
    /// misspelt is shown as it stands. Neither is noticed by who wrote it.
    #[test]
    fn every_translation_is_complete_and_keeps_the_placeholders() {
        let english = english();
        let keys: BTreeSet<&str> = english.iter().map(|(key, _)| key.as_str()).collect();
        let mut wrong = Vec::new();

        for language in &TRANSLATIONS {
            for (key, text) in &english {
                match language.texts.get(key) {
                    None => wrong.push(format!("{} has no {key}", language.code)),
                    Some(translated) if fixed_parts(translated) != fixed_parts(text) => {
                        wrong.push(format!("{} {key}: {translated:?}", language.code));
                    }
                    Some(_) => {}
                }
            }
            for key in language.texts.keys() {
                if !keys.contains(key.as_str()) {
                    wrong.push(format!("{} has {key}, which is not used", language.code));
                }
            }
        }

        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn the_locale_of_the_system_leads_to_a_language() {
        for (locale, language) in [
            ("de-DE", "de"),
            ("de_AT.UTF-8", "de"),
            ("pt-BR", "pt"),
            ("zh-TW", "zh-Hant"),
            ("zh-Hant-HK", "zh-Hant"),
            ("zh-Hans-HK", "zh-Hans"),
            ("zh_CN.UTF-8", "zh-Hans"),
            ("pa-IN", "pa-Guru"),
            ("pa_PK.UTF-8", "pa-Arab"),
            ("pa-Arab-PK", "pa-Arab"),
            ("pa-Guru-PK", "pa-Guru"),
            ("pnb-PK", "pa-Arab"),
            ("fil-PH", "fil"),
            ("tl-PH", "fil"),
            ("ku_TR.UTF-8", "ku"),
            ("kmr-TR", "ku"),
            ("ml-IN", "ml"),
            ("nn-NO", "nb"),
            ("iw-IL", "he"),
            ("cy-GB", "en"),
            ("C", "en"),
            ("", "en"),
        ] {
            assert_eq!(language_for(locale), language, "{locale:?}");
        }
    }

    #[test]
    fn a_choice_is_spoken_and_an_unknown_one_is_not() {
        assert_eq!(language_to_speak(Some("fi")), "fi");
        assert_eq!(language_to_speak(Some("xx")), language_to_speak(None));
    }

    /// What is on the screen follows the language, without a component having
    /// to say that it shows a text.
    #[test]
    fn a_component_is_drawn_again_when_the_language_changes() {
        // In a language of its own, because the locale is the whole
        // process's and other tests read it.
        #[component]
        fn Shows() -> Element {
            let mut draws = use_hook(|| CopyValue::new(0));
            draws += 1;
            let _ = rust_i18n::t!("general.close", locale = "fr");
            rsx! { "{draws}" }
        }

        let mut dom = VirtualDom::new(Shows);
        dom.rebuild_in_place();
        assert_eq!(dioxus_ssr::render(&dom), "1");

        dom.in_scope(ScopeId::ROOT, || *CHANGES.write() += 1);
        dom.render_immediate(&mut dioxus::core::NoOpMutations);
        assert_eq!(dioxus_ssr::render(&dom), "2");
    }
}
