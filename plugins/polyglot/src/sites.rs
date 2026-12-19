use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Site {
    Youdao,
    Tencent,
    Sogou,
    Deepl,
    Microsoft,
    Caiyun,
    Cnki,
    Google,
}

impl Site {
    pub const ALL: [Self; 8] = [
        Self::Youdao,
        Self::Tencent,
        Self::Sogou,
        Self::Deepl,
        Self::Microsoft,
        Self::Caiyun,
        Self::Cnki,
        Self::Google,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Youdao => "youdao",
            Self::Tencent => "tencent",
            Self::Sogou => "sogou",
            Self::Deepl => "deepl",
            Self::Microsoft => "microsoft",
            Self::Caiyun => "caiyun",
            Self::Cnki => "cnki",
            Self::Google => "google",
        }
    }

    pub fn url(self) -> &'static str {
        match self {
            Self::Youdao => "https://fanyi.youdao.com/",
            Self::Tencent => "https://fanyi.qq.com/",
            Self::Sogou => "https://fanyi.sogou.com/",
            Self::Deepl => "https://www.deepl.com/translator",
            Self::Microsoft => "https://cn.bing.com/translator",
            Self::Caiyun => "https://fanyi.caiyunapp.com/",
            Self::Cnki => "https://dict.cnki.net/index",
            Self::Google => "https://translate.google.com/",
        }
    }

    pub fn host(self) -> &'static str {
        self.url()[8..].split('/').next().unwrap()
    }

    // Web content may use query parameters and fragments, but may not
    // navigate another tab, launch a custom scheme, or visit a login site.
    #[cfg(any(test, windows))]
    pub fn allows(self, address: &str) -> bool {
        if !address.starts_with("https://")
            || address.contains('\\')
            || address.chars().any(char::is_control)
        {
            return false;
        }
        let Ok(url) = url::Url::parse(address) else {
            return false;
        };
        if url.port().is_some() || !url.username().is_empty() || url.password().is_some() {
            return false;
        }
        if url.host_str() != Some(self.host())
            && !(self == Self::Microsoft && url.host_str() == Some("www.bing.com"))
        {
            return false;
        }
        let path = url.path().trim_matches('/');
        match self {
            Self::Microsoft => path == "translator",
            Self::Deepl => {
                path == "translator"
                    || path.split_once('/').is_some_and(|(lang, sub)| {
                        (2..=10).contains(&lang.len())
                            && lang.bytes().all(|c| c.is_ascii_alphabetic() || c == b'-')
                            && sub == "translator"
                    })
            }
            Self::Cnki => matches!(path, "" | "index" | "index.html"),
            _ => matches!(path, "" | "index.html"),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub enabled: Vec<Site>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: [Site::Youdao, Site::Tencent, Site::Sogou].into(),
        }
    }
}

impl Settings {
    pub fn load(dir: &Path) -> Option<Self> {
        let path = dir.join("sites.json");
        match path.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Some(Self::default()),
            Ok(meta) if meta.is_file() && meta.len() <= 4096 => {}
            _ => return None,
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .ok()?
            .take(4097)
            .read_to_end(&mut bytes)
            .ok()?;
        let mut prefs: Self = serde_json::from_slice(&bytes).ok()?;
        let mut seen = std::collections::BTreeSet::new();
        prefs.enabled.retain(|site| seen.insert(*site));
        Some(prefs)
    }

    pub fn toggle(&mut self, dir: &Path, site: Site) -> Option<()> {
        fs::create_dir_all(dir).ok()?;
        let mut updated = Self::load(dir)?;
        if self.enabled.contains(&site) {
            updated.enabled.retain(|s| *s != site);
        } else if !updated.enabled.contains(&site) {
            updated.enabled.push(site);
        }
        let mut file = NamedTempFile::new_in(dir).ok()?;
        file.write_all(&serde_json::to_vec(&updated).ok()?).ok()?;
        file.persist(dir.join("sites.json")).ok()?;
        *self = updated;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_order_and_empty_selection_survive_reload() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::write(
            dir.join("sites.json"),
            br#"{"enabled":["google","youdao","google"]}"#,
        )
        .unwrap();
        let mut prefs = Settings::load(dir).unwrap();
        assert_eq!(prefs.enabled, [Site::Google, Site::Youdao]);
        prefs.toggle(dir, Site::Youdao).unwrap();
        prefs.toggle(dir, Site::Google).unwrap();
        assert!(Settings::load(dir).unwrap().enabled.is_empty());
    }

    #[test]
    fn toggling_from_a_second_window_preserves_other_sites() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = Settings::default();
        let mut second = first.clone();
        first.toggle(dir.path(), Site::Cnki).unwrap();
        first.toggle(dir.path(), Site::Google).unwrap();
        second.toggle(dir.path(), Site::Google).unwrap();
        assert!(second.enabled.contains(&Site::Google));
        assert!(second.enabled.contains(&Site::Cnki));
    }

    #[test]
    fn navigation_is_scoped_to_the_selected_https_translator() {
        for site in Site::ALL {
            for candidate in Site::ALL {
                assert_eq!(site.allows(candidate.url()), site == candidate);
            }
        }
        assert!(Site::Deepl.allows("https://www.deepl.com/zh-Hans/translator#en/zh"));
        assert!(Site::Microsoft.allows("https://www.bing.com/translator?setlang=en"));
        for bad in [
            "https://translate.google.com.bad.example/",
            "https://user@translate.google.com/",
            "https://translate.google.com:8080/",
            "http://translate.google.com/",
            "https://translate.google.com/login",
            "file:///C:/local",
            "javascript:void(0)",
            "data:text/plain,x",
            "https://127.0.0.1/",
            "mailto:test@example.org",
        ] {
            assert!(!Site::Google.allows(bad), "{bad}");
        }
    }

    #[test]
    fn only_tab_ids_are_saved_and_bad_settings_are_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let mut prefs = Settings::load(path).unwrap();
        assert_eq!(prefs.enabled, Site::ALL[..3]);
        prefs.toggle(path, Site::Google).unwrap();
        assert_eq!(Settings::load(path).unwrap().enabled, prefs.enabled);
        let file = path.join("sites.json");
        fs::write(&file, br#"{"enabled":["http://invalid"]}"#).unwrap();
        assert!(Settings::load(path).is_none());
        assert!(prefs.toggle(path, Site::Youdao).is_none());
        assert_eq!(
            fs::read(file).unwrap(),
            br#"{"enabled":["http://invalid"]}"#
        );
    }
}
