use crate::config::{Config, DesktopProfile, Profile};
use serde::{Deserialize, Serialize};
use std::path::Path;

const KIND: &str = "settcolor-profiles";
const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfilesFile {
    pub kind: String,
    pub version: u32,
    pub desktop: DesktopProfile,
    pub profiles: Vec<Profile>,
}

impl ProfilesFile {
    pub fn from_config(config: &Config) -> Self {
        Self {
            kind: KIND.into(),
            version: VERSION,
            desktop: config.desktop.clone(),
            profiles: config.profiles.clone(),
        }
    }
}

pub fn export(config: &Config, path: &Path) -> Result<(), String> {
    let json = serde_json::to_string_pretty(&ProfilesFile::from_config(config))
        .map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

pub fn read(path: &Path) -> Result<ProfilesFile, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse(&text)
}

pub fn parse(text: &str) -> Result<ProfilesFile, String> {
    let file: ProfilesFile = serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| format!("arquivo inválido: {e}"))?;
    if file.kind != KIND {
        return Err("arquivo não é uma exportação de perfis do SETTColor".into());
    }
    if file.version > VERSION {
        return Err(format!(
            "exportação de versão {} é mais nova que a suportada ({VERSION})",
            file.version
        ));
    }
    Ok(file)
}

/// Keeps existing profiles, overwriting the ones with the same executable path.
pub fn merge(config: &Config, file: &ProfilesFile) -> Config {
    let mut merged = config.clone();
    for profile in &file.profiles {
        match merged
            .profiles
            .iter_mut()
            .find(|p| p.path.eq_ignore_ascii_case(&profile.path))
        {
            Some(existing) => *existing = profile.clone(),
            None => merged.profiles.push(profile.clone()),
        }
    }
    merged
}

pub fn replace(config: &Config, file: &ProfilesFile) -> Config {
    Config {
        desktop: file.desktop.clone(),
        profiles: file.profiles.clone(),
        ..config.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Attr;

    fn profile(name: &str, path: &str, saturation: i32) -> Profile {
        Profile {
            name: name.into(),
            path: path.into(),
            colors: [(
                r"\\.\DISPLAY1".into(),
                [(Attr::Saturation, saturation)].into(),
            )]
            .into(),
            ..Default::default()
        }
    }

    fn config_with(profiles: Vec<Profile>) -> Config {
        Config {
            profiles,
            hotkey: "F8".into(),
            ..Config::default()
        }
    }

    #[test]
    fn roundtrip_through_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.json");
        let config = config_with(vec![profile("CS2", r"C:\g\cs2.exe", 180)]);
        export(&config, &path).unwrap();
        let file = read(&path).unwrap();
        assert_eq!(file.profiles.len(), 1);
        assert_eq!(file.profiles[0].name, "CS2");
    }

    #[test]
    fn merge_overwrites_same_path_and_keeps_others() {
        let config = config_with(vec![
            profile("CS2", r"C:\g\cs2.exe", 150),
            profile("LoL", r"C:\g\lol.exe", 120),
        ]);
        let file = ProfilesFile::from_config(&config_with(vec![
            profile("CS2 novo", r"C:\G\CS2.EXE", 190),
            profile("Valorant", r"C:\g\val.exe", 170),
        ]));
        let merged = merge(&config, &file);
        let names: Vec<_> = merged.profiles.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["CS2 novo", "LoL", "Valorant"]);
    }

    #[test]
    fn replace_swaps_profiles_but_keeps_settings() {
        let config = config_with(vec![profile("CS2", r"C:\g\cs2.exe", 150)]);
        let file = ProfilesFile::from_config(&Config::default());
        let replaced = replace(&config, &file);
        assert!(replaced.profiles.is_empty());
        assert_eq!(replaced.hotkey, "F8");
    }

    #[test]
    fn rejects_foreign_or_newer_files() {
        assert!(parse(r#"{"kind":"other","version":1,"desktop":{},"profiles":[]}"#).is_err());
        assert!(
            parse(r#"{"kind":"settcolor-profiles","version":99,"desktop":{},"profiles":[]}"#)
                .is_err()
        );
        assert!(parse("{not json").is_err());
    }
}
