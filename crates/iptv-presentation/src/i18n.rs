//! Interface languages and translations. Pure, deterministic and platform independent.
//! English source messages are keys; untranslated messages retain their source text.
//!
//! [`translate`] looks a fixed message up. [`format()`] does the same for a
//! [message] with named placeholders and plural forms, chosen by
//! the language's own [plural rules](plural). [`calendar`] has each
//! language's day and month names; [`clock`](crate::clock) writes dates
//! and times with them.

pub mod calendar;
pub mod message;
pub mod plural;

pub use message::{Arg, Args};

/// A supported interface language. Names stay in their own language so the
/// language picker remains usable after an accidental selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    pub tag: &'static str,
    pub name: &'static str,
}

/// Column order in the UTF-8 catalog (English is the source column).
pub const LANGUAGES: &[Language] = &[
    Language {
        tag: "en",
        name: "English",
    },
    Language {
        tag: "es",
        name: "Español",
    },
    Language {
        tag: "fr",
        name: "Français",
    },
    Language {
        tag: "de",
        name: "Deutsch",
    },
    Language {
        tag: "it",
        name: "Italiano",
    },
    // The Portuguese catalog uses European Portuguese vocabulary (e.g.
    // "ecrã", "ficheiro", "definições") and CLDR pt-PT plural rules (zero
    // other, one one, million many). Regional locales like pt-BR resolve
    // to it as the closest match.
    Language {
        tag: "pt",
        name: "Português",
    },
    Language {
        tag: "ru",
        name: "Русский",
    },
    Language {
        tag: "zh",
        name: "简体中文",
    },
    Language {
        tag: "zh-Hant",
        name: "繁體中文",
    },
    Language {
        tag: "ja",
        name: "日本語",
    },
    Language {
        tag: "ko",
        name: "한국어",
    },
];

/// Resolve regional/script tags, including POSIX locale names. Unsupported
/// languages fall back to English; Chinese regions select the right script.
/// The single supported Portuguese catalog is European (vocabulary and
/// pt-PT plural rules); Brazilian locales (`pt-BR`) resolve to it.
pub fn resolve(preference: &str, system: Option<&str>) -> &'static Language {
    let tag = if preference == "system" {
        system.unwrap_or("en")
    } else {
        preference
    };
    let normalized = tag.trim().replace('_', "-").to_ascii_lowercase();
    let tag = normalized.split(['.', '@']).next().unwrap_or("");
    let parts: Vec<_> = tag.split('-').collect();
    let base = parts.first().copied().unwrap_or("");
    let language = if base == "zh" {
        if parts.contains(&"hant")
            || (!parts.contains(&"hans") && parts.iter().any(|p| matches!(*p, "tw" | "hk" | "mo")))
        {
            "zh-Hant"
        } else {
            "zh"
        }
    } else {
        base
    };
    LANGUAGES
        .iter()
        .find(|l| l.tag == language)
        .unwrap_or(&LANGUAGES[0])
}

/// `value` with at most `digits` decimals, trailing zeros dropped, in
/// `language`'s digits: a comma before the decimals where the language
/// writes one (Spanish, French, German, Italian, Portuguese, Russian), a
/// point elsewhere. `59.94006` with 3 decimals is "59.94" in English and
/// "59,94" in German; `50.0` is "50" in both.
pub fn decimal(language: &Language, value: f64, digits: usize) -> String {
    let text = format!("{value:.digits$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    // A value that rounds to zero is "0", never "-0".
    let text = if text == "-0" { "0" } else { text };
    match language.tag {
        "es" | "fr" | "de" | "it" | "pt" | "ru" => text.replace('.', ","),
        _ => text.to_owned(),
    }
}

const CATALOG: &str = include_str!("i18n/messages.tsv");

type Catalog = std::collections::HashMap<&'static str, Vec<&'static str>>;
static MESSAGES: std::sync::OnceLock<Catalog> = std::sync::OnceLock::new();

fn messages() -> &'static Catalog {
    MESSAGES.get_or_init(|| {
        CATALOG
            .lines()
            .filter(|line| !line.is_empty())
            .map(|line| {
                let columns: Vec<_> = line.split('\t').collect();
                (columns[0], columns)
            })
            .collect()
    })
}

/// The catalog's text for `source` in `language`: `None` for English
/// (the source is the text), a missing translation, an unknown message or an unknown language.
fn find(language: &Language, source: &str) -> Option<&'static str> {
    let column = LANGUAGES.iter().position(|l| l.tag == language.tag)?;
    if column == 0 {
        return None;
    }
    messages()
        .get(source)
        .and_then(|row| row.get(column))
        .copied()
        .filter(|s| !s.is_empty())
}

/// Translate only application-owned messages, never playlist/channel/EPG text.
/// Unknown source text and unsupported languages safely retain English.
pub fn translate<'a>(language: &Language, source: &'a str) -> &'a str {
    find(language, source).unwrap_or(source)
}

/// As [`translate`], for a [message] with placeholders: `source`
/// in `language` with `args` filled in and each plural's form chosen by
/// the count it names.
///
/// A message without a translation is formatted from its English source by
/// English rules, so a count never selects a form the text does not have.
pub fn format(language: &Language, source: &str, args: &Args<'_>) -> String {
    match find(language, source) {
        Some(translated) => message::render(translated, language.tag, args),
        None => message::render(source, LANGUAGES[0].tag, args),
    }
}

/// Whether the catalog has a row for `source`: for the checks that no
/// message reaches [`translate`] or [`format()`] without one.
pub fn is_cataloged(source: &str) -> bool {
    messages().contains_key(source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn french_names_the_wait_for_a_recording_as_a_release_by_it() {
        assert_eq!(
            translate(
                resolve("fr", None),
                "Waiting for the recording to free the connection",
            ),
            "En attente de la libération de la connexion par l’enregistrement",
        );
    }

    #[test]
    fn decimals_follow_the_language() {
        let of = |tag, value, digits| decimal(resolve(tag, None), value, digits);
        assert_eq!(of("en", 59.940_059_661_865_234, 3), "59.94");
        assert_eq!(of("de", 59.940_059_661_865_234, 3), "59,94");
        assert_eq!(of("fr", 23.976, 3), "23,976");
        assert_eq!(of("ja", 29.970_029_830_932_617, 3), "29.97");
        assert_eq!(of("ru", 50.0, 3), "50");
        assert_eq!(of("en", 60.000_1, 2), "60");
        assert_eq!(of("en", 120.0, 0), "120");
        assert_eq!(of("en", -0.0001, 2), "0");
        for language in LANGUAGES {
            assert!(!decimal(language, 25.0, 3).contains(['.', ',']));
        }
    }

    #[test]
    fn regional_and_system_preferences_resolve() {
        for (tag, expected) in [
            ("es-MX", "es"),
            ("pt_BR.UTF-8", "pt"),
            ("ZH_tw", "zh-Hant"),
            ("zh-HK", "zh-Hant"),
            ("zh-Hans-TW", "zh"),
            ("zh-Hant-CN", "zh-Hant"),
            ("ja-JP", "ja"),
            ("xx", "en"),
            ("C", "en"),
        ] {
            assert_eq!(resolve(tag, None).tag, expected, "{tag}");
        }
        assert_eq!(resolve("system", Some("fr-CA")).tag, "fr");
        assert_eq!(resolve("de", Some("es")).tag, "de");
        assert_eq!(resolve("system", None).tag, "en");
    }

    #[test]
    fn catalog_has_unique_sources_and_valid_columns() {
        let mut seen = std::collections::HashSet::new();
        for line in CATALOG.lines() {
            let columns: Vec<_> = line.split('\t').collect();
            assert!(columns.len() <= LANGUAGES.len(), "{line}");
            assert!(seen.insert(columns[0]), "duplicate: {}", columns[0]);
            assert!(!columns[0].trim().is_empty(), "{line}");
            assert!(
                columns[1..]
                    .iter()
                    .all(|c| c.is_empty() || !c.trim().is_empty()),
                "{line}"
            );
            for language in LANGUAGES {
                assert!(!translate(language, columns[0]).is_empty());
            }
        }
        assert!(seen.len() >= 100);
    }

    /// A translation has the placeholders of its source, no more and no
    /// fewer, and each plural has the forms its language needs. Without
    /// this a count would silently fall back to `other`, or a value would
    /// show as `{name}`.
    #[test]
    fn translations_keep_their_placeholders_and_have_their_plural_forms() {
        let mut formatted = 0;
        for line in CATALOG.lines() {
            let columns: Vec<_> = line.split('\t').collect();
            let source = columns[0];
            if !source.contains(['{', '}']) {
                // Fixed text: `translate` shows it as written, and no
                // translation may turn it into a message.
                for (language, text) in LANGUAGES.iter().zip(&columns) {
                    assert!(!text.contains(['{', '}']), "{}: {source}", language.tag);
                }
                continue;
            }
            formatted += 1;
            let expected = message::shape(source)
                .unwrap_or_else(|e| panic!("{source}: {} at {}", e.why, e.at));
            for (language, text) in LANGUAGES
                .iter()
                .zip(&columns)
                .filter(|(_, text)| !text.is_empty())
            {
                let tag = language.tag;
                let shape = message::shape(text)
                    .unwrap_or_else(|e| panic!("{tag}: {text}: {} at {}", e.why, e.at));
                assert_eq!(shape.names, expected.names, "{tag}: {text}");
                let selects_on = |shape: &message::Shape| {
                    let mut names: Vec<_> =
                        shape.plurals.iter().map(|(name, _)| name.clone()).collect();
                    names.sort();
                    names
                };
                assert_eq!(selects_on(&shape), selects_on(&expected), "{tag}: {text}");
                let forms = plural::forms(tag).unwrap();
                for (name, categories) in &shape.plurals {
                    for required in forms.required {
                        assert!(
                            categories.contains(required),
                            "{tag}: {text}: {name} lacks its {} form",
                            required.keyword()
                        );
                    }
                    for category in categories {
                        assert!(
                            forms.required.contains(category) || forms.optional.contains(category),
                            "{tag}: {text}: {name} has a {} form the language never selects",
                            category.keyword()
                        );
                    }
                }
            }
        }
        assert!(formatted >= 40, "{formatted} messages with placeholders");
    }

    #[test]
    fn formats_counts_by_each_languages_rules() {
        const CHANNELS: &str = "{count, plural, one {# channel} other {# channels}}";
        let of = |tag: &str, n: u64| format(resolve(tag, None), CHANNELS, &[("count", n.into())]);
        assert_eq!(of("en", 1), "1 channel");
        assert_eq!(of("en", 5), "5 channels");
        assert_eq!(of("es", 1), "1 canal");
        assert_eq!(of("es", 5), "5 canales");
        assert_eq!(of("fr", 0), "0 chaîne");
        assert_eq!(of("fr", 2), "2 chaînes");
        assert_eq!(of("de", 1), "1 Sender");
        assert_eq!(of("pt", 0), "0 canais");
        assert_eq!(of("pt", 1), "1 canal");
        assert_eq!(of("pt", 2), "2 canais");
        assert_eq!(of("pt-BR", 0), "0 canais");
        assert_eq!(of("ru", 1), "1 канал");
        assert_eq!(of("ru", 2), "2 канала");
        assert_eq!(of("ru", 5), "5 каналов");
        assert_eq!(of("ru", 21), "21 канал");
        assert_eq!(of("ru", 112), "112 каналов");
        assert_eq!(of("zh", 5), "5 个频道");
        assert_eq!(of("zh-TW", 5), "5 個頻道");
        assert_eq!(of("ja", 1), "1チャンネル");
        assert_eq!(of("ko", 3), "채널 3개");
    }

    #[test]
    fn formats_placeholders_where_each_language_puts_them() {
        let args = [("name", "Synthetic".into())];
        let of = |tag: &str| format(resolve(tag, None), "Delete “{name}”?", &args);
        assert_eq!(of("en"), "Delete “Synthetic”?");
        assert_eq!(of("es"), "¿Eliminar «Synthetic»?");
        assert_eq!(of("de"), "„Synthetic“ löschen?");
        assert_eq!(of("ja"), "「Synthetic」を削除しますか？");
    }

    #[test]
    fn an_uncataloged_message_is_formatted_by_english_rules() {
        const NEW: &str = "{count, plural, one {# synthetic row} other {# synthetic rows}}";
        assert!(!is_cataloged(NEW));
        // 21 is singular in Russian; the English text has no such form.
        let russian = resolve("ru", None);
        assert_eq!(
            format(russian, NEW, &[("count", 21u32.into())]),
            "21 synthetic rows"
        );
        assert_eq!(
            format(russian, NEW, &[("count", 1u32.into())]),
            "1 synthetic row"
        );
        assert!(is_cataloged("Settings"));
        assert!(!is_cataloged("Ajustes"), "only the source column is a key");
    }

    #[test]
    fn translates_and_preserves_unknown_messages() {
        assert_eq!(translate(resolve("es", None), "Settings"), "Ajustes");
        assert_eq!(translate(resolve("zh-TW", None), "Settings"), "設定");
        assert_eq!(translate(resolve("en", None), "Settings"), "Settings");
        assert_eq!(
            translate(resolve("fr", None), "Untranslated message"),
            "Untranslated message"
        );
    }
}
