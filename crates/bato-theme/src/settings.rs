//! Persisted client settings, shared by every native client.
//!
//! Lives in `~/.config/<slug>/settings.json`, the same file the Electron shell
//! uses for `backendUrl`, so switching an app between the Electron and native
//! clients keeps the server address. Electron keeps the look settings in
//! localStorage instead; the native client stores them here alongside. Unknown
//! keys are preserved on save so the two clients never erase each other's data.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ThemeId;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Saved backend address; `None` falls back to [`backend_url`]'s defaults.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backend_url: Option<String>,
    pub theme: ThemeId,
    /// Raw accent as chosen (`#rrggbb`); `None` = the app's brand accent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    /// UI scale, percent (one of [`crate::SCALES`]).
    pub scale: u32,
    /// Content width "Full" (true) vs "Comfortable" 896px (false).
    pub wide: bool,
    pub text_select: bool,
    pub sidebar_collapsed: bool,
    /// Every key this struct does not know, kept verbatim.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            backend_url: None,
            theme: ThemeId::Dark,
            accent: None,
            scale: 100,
            wide: false,
            text_select: false,
            sidebar_collapsed: false,
            extra: Map::new(),
        }
    }
}

/// `~/.config/<slug>` (`$XDG_CONFIG_HOME/<slug>`); on Windows
/// `%APPDATA%\<slug>`, where Electron keeps its userData.
pub fn config_dir(slug: &str) -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(default_config_base);
    base.join(slug)
}

#[cfg(not(windows))]
fn default_config_base() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
}

#[cfg(windows)]
fn default_config_base() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
                .join("AppData")
                .join("Roaming")
        })
}

impl Settings {
    pub fn path(slug: &str) -> PathBuf {
        config_dir(slug).join("settings.json")
    }

    /// Never fails: a missing or corrupt file yields defaults (like main.js),
    /// a value this version cannot read only its own default.
    pub fn load(slug: &str) -> Self {
        Self::load_from(&Self::path(slug))
    }

    pub fn load_from(path: &Path) -> Self {
        let all: Map<String, Value> = fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let read = |m: Map<String, Value>| serde_json::from_value::<Self>(Value::Object(m));
        read(all.clone()).unwrap_or_else(|_| {
            let good = all.into_iter().filter(|(k, v)| {
                let one = Map::from_iter([(k.clone(), v.clone())]);
                read(one).is_ok()
            });
            read(good.collect()).unwrap_or_default()
        })
    }

    pub fn save(&self, slug: &str) -> io::Result<()> {
        self.save_to(&Self::path(slug))
    }

    /// Atomic write (temp file + rename) so a crash never leaves half a file.
    /// A file there that is no settings file at all (damaged, or a slip while
    /// editing it by hand) is kept as `settings.json.broken`.
    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        if let Ok(old) = fs::read(path)
            && !old.trim_ascii().is_empty()
            && serde_json::from_slice::<Map<String, Value>>(&old).is_err()
        {
            fs::rename(path, path.with_extension("json.broken"))?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(tmp, path)
    }

    /// The accent to derive the palette from.
    pub fn accent_or<'a>(&'a self, brand_default: &'a str) -> &'a str {
        self.accent.as_deref().unwrap_or(brand_default)
    }

    pub fn scale_factor(&self) -> f32 {
        self.scale as f32 / 100.0
    }
}

/// Backend URL resolution, same order as `bridge.ts`: `BATO_BACKEND_URL`
/// (a supervisor handing over a bundled server), then the saved address,
/// then `http://localhost:8080`. Trailing slashes are trimmed.
pub fn backend_url(settings: &Settings) -> String {
    std::env::var("BATO_BACKEND_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            settings
                .backend_url
                .clone()
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| "http://localhost:8080".into())
        .trim()
        .trim_end_matches('/')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_keeps_unknown_keys() {
        let dir = std::env::temp_dir().join(format!("bato-theme-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            &path,
            r#"{"backendUrl":"http://10.0.0.5:42100","electronOnly":{"x":1},"theme":"dim"}"#,
        )
        .unwrap();

        let mut s = Settings::load_from(&path);
        assert_eq!(s.theme, ThemeId::Dim);
        assert_eq!(s.backend_url.as_deref(), Some("http://10.0.0.5:42100"));
        assert_eq!(s.scale, 100);
        s.scale = 110;
        s.save_to(&path).unwrap();

        let raw: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["electronOnly"]["x"], 1);
        assert_eq!(raw["scale"], 110);
        assert_eq!(raw["backendUrl"], "http://10.0.0.5:42100");
        fs::remove_dir_all(dir).unwrap();
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bato-theme-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// One value this version cannot read (a theme of a newer one, a scale
    /// written as a fraction) must not cost the rest at the next save.
    #[test]
    fn one_unreadable_value_keeps_the_others() {
        let dir = scratch("odd-value");
        let path = dir.join("settings.json");
        fs::write(
            &path,
            r#"{"backendUrl":"http://10.0.0.5:42100","theme":"sepia","scale":110.5,"wide":true,"bookmarks":["/a"]}"#,
        )
        .unwrap();
        let s = Settings::load_from(&path);
        assert_eq!(s.backend_url.as_deref(), Some("http://10.0.0.5:42100"));
        assert!(s.wide);
        assert_eq!((s.theme, s.scale), (ThemeId::Dark, 100));
        s.save_to(&path).unwrap();
        let raw: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["bookmarks"][0], "/a");
        assert_eq!(raw["backendUrl"], "http://10.0.0.5:42100");
        fs::remove_dir_all(dir).unwrap();
    }

    /// A file that is no JSON at all is put aside before the first save.
    #[test]
    fn a_broken_file_is_kept_aside() {
        let dir = scratch("broken");
        let path = dir.join("settings.json");
        let broken = r#"{"backendUrl":"http://10.0.0.5:42100","bookmarks":["/a""#;
        fs::write(&path, broken).unwrap();
        let mut s = Settings::load_from(&path);
        assert_eq!(s, Settings::default());
        s.save_to(&path).unwrap();
        s.wide = true;
        s.save_to(&path).unwrap();
        assert!(Settings::load_from(&path).wide);
        let aside = dir.join("settings.json.broken");
        assert_eq!(fs::read_to_string(aside).unwrap(), broken);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupt_file_gives_defaults() {
        let dir = std::env::temp_dir().join(format!("bato-theme-corrupt-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, "{not json").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        fs::remove_dir_all(dir).unwrap();
    }
}
