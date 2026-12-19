//! Cached JSON resources. Each plugin has a private set of messages.
use serde::{Deserialize, Serialize};
use std::sync::{LazyLock, RwLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    System,
    Zh,
    En,
}

impl Language {
    pub fn resolve(self) -> Lang {
        match self {
            Self::Zh => Lang::Zh,
            Self::En => Lang::En,
            Self::System => {
                let locale = std::env::var("KEYWAKE_LANG")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(sys_locale::get_locale);
                Lang::from_locale(locale.as_deref().unwrap_or("zh"))
            }
        }
    }
}

static CURRENT: LazyLock<RwLock<Lang>> = LazyLock::new(|| RwLock::new(Language::System.resolve()));

/// Call again with System after an OS locale change to refresh the cached locale.
pub fn set_language(language: Language) {
    let lang = language.resolve();
    *CURRENT.write().unwrap() = lang;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
}

impl Lang {
    pub fn current() -> Self {
        *CURRENT.read().unwrap()
    }

    pub fn from_locale(locale: &str) -> Self {
        if locale
            .split(['-', '_'])
            .next()
            .is_some_and(|code| code.eq_ignore_ascii_case("en"))
        {
            Self::En
        } else {
            Self::Zh
        }
    }

    pub fn text(self, key: &str) -> &'static str {
        crate::embedded_messages!().get(self, key)
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Zh => "zh",
            Self::En => "en",
        }
    }
}

/// Embed shared UI messages at build time, in the caller's own namespace.
#[macro_export]
macro_rules! embedded_messages {
    () => {{
        static MESSAGES: std::sync::LazyLock<$crate::Messages> = std::sync::LazyLock::new(|| {
            $crate::Messages::from_json(
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/locales/zh.json")),
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/locales/en.json")),
            )
            .expect("invalid bundled locales")
        });
        &*MESSAGES
    }};
}

use std::{collections::BTreeMap, fs, path::Path};
type Bundle = BTreeMap<String, String>;

#[derive(Default, Debug)]
pub struct Messages {
    translations: BTreeMap<String, Bundle>,
}

fn parse(source: &str) -> serde_json::Result<Bundle> {
    serde_json::from_str(source.trim_start_matches('\u{feff}'))
}

impl Messages {
    pub fn from_json(zh: &str, en: &str) -> serde_json::Result<Self> {
        Ok(Self {
            translations: BTreeMap::from([("zh".into(), parse(zh)?), ("en".into(), parse(en)?)]),
        })
    }

    pub fn from_plugin(plugin: &Path) -> Self {
        #[derive(Deserialize, Default)]
        struct Manifest {
            #[serde(default)]
            languages: Vec<String>,
        }
        let spec: Manifest = fs::read_to_string(plugin.join("plugin.json"))
            .ok()
            .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default();
        Self::from_directory(&plugin.join("locales"), &spec.languages)
    }

    pub fn from_directory(dir: &Path, languages: &[String]) -> Self {
        let mut result = Self::default();
        let default = ["zh".to_string(), "en".to_string()];
        let tags = if languages.is_empty() {
            &default[..]
        } else {
            languages
        };
        for tag in tags.iter().filter(|tag| {
            !tag.is_empty()
                && tag
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == b'-')
        }) {
            let path = dir.join(format!("{tag}.json"));
            if let Some(bundle) = fs::read_to_string(path)
                .ok()
                .and_then(|text| parse(&text).ok())
            {
                result.translations.insert(tag.to_ascii_lowercase(), bundle);
            }
        }
        result
    }

    pub fn get(&self, lang: Lang, key: &str) -> &str {
        let lookup = |bundle: &Bundle| bundle.get(key).is_some_and(|v| !v.trim().is_empty());
        let preferred = lang.code();
        let regional = |tag: &str| tag.split('-').next() == Some(preferred);
        self.translations
            .get(preferred)
            .filter(|b| lookup(b))
            .or_else(|| {
                self.translations
                    .iter()
                    .find(|(t, b)| regional(t) && lookup(b))
                    .map(|(_, b)| b)
            })
            .or_else(|| self.translations.get("zh").filter(|b| lookup(b)))
            .or_else(|| self.translations.values().find(|b| lookup(b)))
            .map(|b| b[key].as_str())
            .unwrap_or("…")
    }

    pub fn text(&self, key: &str) -> &str {
        self.get(Lang::current(), key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_and_missing_messages_fall_back() {
        assert_eq!(Lang::from_locale("en_US"), Lang::En);
        assert_eq!(Lang::from_locale("zh-Hans"), Lang::Zh);
        assert_eq!(Lang::from_locale("fr"), Lang::Zh);
        let messages = Messages::from_json(
            r#"{"a":"中文 = \"标题\"\n\n第二段","b":""}"#,
            r#"{"b":"English"}"#,
        )
        .unwrap();
        assert_eq!(messages.get(Lang::En, "a"), "中文 = \"标题\"\n\n第二段");
        assert_eq!(messages.get(Lang::Zh, "b"), "English");
        assert_eq!(messages.get(Lang::Zh, "missing"), "…");
        assert!(Messages::from_json(r#"{"a":null}"#, "{}").is_err());
    }

    #[test]
    fn language_switches_without_restarting_or_replacing_plugin_messages() {
        let messages =
            Messages::from_json(r#"{"title":"独立插件"}"#, r#"{"title":"My plugin"}"#).unwrap();
        for language in [Language::En, Language::Zh, Language::System] {
            set_language(language);
            let lang = Lang::current();
            assert_eq!(lang, language.resolve());
            assert_eq!(
                messages.text("title"),
                if lang == Lang::En {
                    "My plugin"
                } else {
                    "独立插件"
                }
            );
        }
    }

    #[test]
    fn shipped_key_sets_match_in_each_namespace() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for namespace in [
            "crates/catalog",
            "crates/scaffold",
            "crates/i18n",
            "crates/locations",
            "launcher",
            "plugins/scratchpad",
            "examples/hello",
        ] {
            let strings = Messages::from_plugin(&root.join(namespace));
            let zh = &strings.translations["zh"];
            let en = &strings.translations["en"];
            assert!(!zh.is_empty() && zh.keys().eq(en.keys()), "{namespace}");
            for text in [zh, en] {
                assert!(text.values().all(|s| !s.trim().is_empty()), "{namespace}");
            }
        }
    }

    #[test]
    fn plugin_manifest_limits_lookup_and_bad_json_falls_back() {
        let dir = std::env::temp_dir().join(format!("kw-i18n-{}", std::process::id()));
        let locales = dir.join("locales");
        fs::create_dir_all(&locales).unwrap();
        fs::write(
            dir.join("plugin.json"),
            r#"{"languages":["zh","en","../escape"]}"#,
        )
        .unwrap();
        fs::write(locales.join("zh.json"), r#"{"title":"一"}"#).unwrap();
        fs::write(locales.join("en.json"), "{").unwrap();
        fs::write(locales.join("de.json"), r#"{"hidden":"no"}"#).unwrap();
        fs::write(dir.join("escape.json"), r#"{"hidden":"no"}"#).unwrap();
        let loaded = Messages::from_plugin(&dir);
        assert_eq!(loaded.get(Lang::En, "title"), "一");
        assert_eq!(loaded.get(Lang::Zh, "hidden"), "…");
        fs::remove_dir_all(dir).unwrap();
    }
}
