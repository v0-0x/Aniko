//! What an extension says about itself.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::permissions::{Permissions, PluginPart};
use crate::util::text::regex;
use crate::util::{Error, Result};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    #[serde(rename = "onlinestream-provider")]
    Online,
    #[serde(rename = "anime-torrent-provider")]
    Torrents,
    #[serde(rename = "manga-provider")]
    Manga,
    Plugin,
    /// Sites with anime and manga that AniList lacks. Aniko can't use them
    /// either.
    CustomSource,
    #[default]
    #[serde(other)]
    Unknown,
}

impl Kind {
    /// Those there are, in the order they're shown in.
    pub const ALL: [Self; 5] = [
        Self::Online,
        Self::Torrents,
        Self::Manga,
        Self::Plugin,
        Self::CustomSource,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Online => "Watch online",
            Self::Torrents => "Torrents",
            Self::Manga => "Manga",
            Self::Plugin => "Plugins",
            Self::CustomSource => "Custom sources",
            Self::Unknown => "Something else",
        }
    }

    /// Whether Sabiko can use them.
    pub fn is_supported(self) -> bool {
        !matches!(self, Self::CustomSource | Self::Unknown)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(rename = "manifestURI")]
    pub manifest_uri: String,
    /// `typescript` or `javascript`.
    pub language: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub description: String,
    pub author: String,
    pub icon: String,
    pub website: String,
    pub notes: String,
    /// Where there's more about it.
    pub readme: String,
    /// The language of what it finds.
    pub lang: String,
    pub user_config: Option<UserConfig>,
    /// Its code, or where that is.
    #[serde(skip_serializing)]
    pub payload: String,
    #[serde(rename = "payloadURI")]
    pub payload_uri: String,
    pub is_development: bool,
    pub plugin: Option<PluginPart>,
}

/// What can be set up.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UserConfig {
    pub version: i64,
    /// It doesn't work before that.
    pub requires_config: bool,
    pub fields: Vec<ConfigField>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ConfigField {
    /// `text`, `switch` or `select`.
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub label: String,
    pub options: Vec<ConfigOption>,
    pub default: String,
    pub description: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigOption {
    pub value: String,
    pub label: String,
}

/// How the user set it up.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedConfig {
    /// The version of the fields it's for.
    pub version: i64,
    pub values: BTreeMap<String, String>,
}

static ID: LazyLock<Regex> = LazyLock::new(|| regex(r"^[a-zA-Z][a-zA-Z0-9\-_.]{0,62}[a-zA-Z0-9]$"));

impl Manifest {
    pub fn check(&self) -> Result<()> {
        let parts = [("name", &self.name), ("version", &self.version)];
        if let Some((part, _)) = parts.iter().find(|(_, value)| value.is_empty()) {
            return Err(Error(format!("The extension's manifest has no {part}.")));
        }
        if !ID.is_match(&self.id) {
            return Err(Error(format!("“{}” can't be an extension's id.", self.id)));
        }
        if !self.kind.is_supported() {
            return Err(Error(format!(
                "Sabiko can't use this kind of extension yet ({}).",
                self.kind.name()
            )));
        }
        let api = self.plugin.as_ref().map(|plugin| &*plugin.version);
        if self.kind == Kind::Plugin && api != Some("1") {
            return Err(Error::new(
                "The plugin is made for another version of Seanime.",
            ));
        }
        if self.is_development {
            return Err(Error::new(
                "It's still being developed: only its author can use it.",
            ));
        }
        match self.language.to_lowercase().as_str() {
            "typescript" | "javascript" | "" => Ok(()),
            other => Err(Error(format!("Sabiko can't run {other}."))),
        }
    }

    /// What it asks for as a plugin.
    pub fn permissions(&self) -> Permissions {
        let plugin = self.plugin.as_ref();
        plugin.map(|p| p.permissions.clone()).unwrap_or_default()
    }

    pub fn is_typescript(&self) -> bool {
        self.language.eq_ignore_ascii_case("typescript")
    }

    /// What's wrong with how it's set up, if something is.
    pub fn config_error(&self, saved: &SavedConfig) -> Option<&'static str> {
        let config = self.user_config.as_ref().filter(|c| c.requires_config)?;
        if saved.values.is_empty() {
            Some("It has to be set up first.")
        } else if saved.version != config.version {
            Some("Its settings changed: set it up again.")
        } else {
            None
        }
    }

    /// What each field is set to, by the user or else by default.
    pub fn values(&self, saved: &SavedConfig) -> BTreeMap<String, String> {
        let fields = self.user_config.iter().flat_map(|c| &c.fields);
        fields
            .map(|field| {
                let value = saved.values.get(&field.name).filter(|v| !v.is_empty());
                let value = value.unwrap_or(&field.default);
                (field.name.clone(), value.clone())
            })
            .collect()
    }
}

/// Puts the values where the code has a `{{name}}`.
pub fn fill_in(code: &str, values: &BTreeMap<String, String>) -> String {
    values.iter().fold(code.to_owned(), |code, (name, value)| {
        code.replace(&format!("{{{{{name}}}}}"), value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(json: &str) -> Manifest {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn checks_manifests() {
        let good = r#"{"id":"some-one","name":"One","version":"1.0","type":"manga-provider","language":"typescript"}"#;
        assert_eq!(manifest(good).check(), Ok(()));
        for (from, to) in [
            ("some-one", "../one"),
            ("some-one", "x"),
            ("manga-provider", "plugin"),
            ("manga-provider", "custom-source"),
            ("manga-provider", "something-new"),
            ("typescript", "go"),
            ("1.0", ""),
        ] {
            assert!(manifest(&good.replace(from, to)).check().is_err(), "{to}");
        }
    }

    #[test]
    fn knows_plugins() {
        let json = r#"{"id":"some-one","name":"One","version":"1.0","type":"plugin","plugin":{
            "version":"1","permissions":{"scopes":["storage"],"allow":{"networkAccess":{
            "allowedDomains":["a.example"],"reasoning":"Its data"}}}}}"#;
        let plugin = manifest(json);
        assert_eq!(plugin.check(), Ok(()));
        assert!(plugin.permissions().has("storage"));
        assert_eq!(plugin.permissions().domains(), ["a.example"]);
    }

    #[test]
    fn fills_in_what_the_user_set() {
        let manifest = manifest(
            r#"{"userConfig":{"version":2,"requiresConfig":true,"fields":[
                {"name":"api","type":"text","default":"https://a.example"},
                {"name":"key","type":"text"}]}}"#,
        );
        let mut saved = SavedConfig::default();
        assert!(manifest.config_error(&saved).is_some());
        saved.version = 2;
        saved.values.insert("key".into(), "abc".into());
        assert_eq!(manifest.config_error(&saved), None);
        let values = manifest.values(&saved);
        let code = fill_in("get('{{api}}?k={{key}}')", &values);
        assert_eq!(code, "get('https://a.example?k=abc')");
    }
}
