use crate::config::Profile;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct Foreground {
    pub path: Option<String>,
    pub exe: Option<String>,
    pub device: Option<String>,
}

fn normalized(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

pub fn match_profile(profiles: &[Profile], fg: &Foreground) -> Option<usize> {
    let fg_path = fg.path.as_deref().map(normalized);
    let fg_exe = fg
        .exe
        .as_deref()
        .map(|e| e.trim_end_matches(".exe").to_lowercase())
        .or_else(|| fg_path.as_deref().and_then(exe_stem));

    if fg_path
        .as_deref()
        .and_then(|p| Path::new(p).file_name())
        .map(|f| f.to_string_lossy().to_lowercase())
        == Some("settcolor.exe".into())
    {
        return None;
    }

    profiles
        .iter()
        .position(|p| fg_path.as_deref().is_some_and(|f| normalized(&p.path) == f))
        .or_else(|| {
            profiles.iter().position(|p| {
                let expected = if p.exe.is_empty() {
                    Path::new(&p.path)
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_lowercase())
                        .unwrap_or_default()
                } else {
                    p.exe.trim_end_matches(".exe").to_lowercase()
                };
                fg_exe.as_deref() == Some(expected.as_str())
            })
        })
}

fn exe_stem(path: &str) -> Option<String> {
    Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(name: &str, path: &str, exe: &str) -> Profile {
        Profile {
            name: name.into(),
            path: path.into(),
            exe: exe.into(),
            ..Default::default()
        }
    }

    #[test]
    fn exact_path_wins_over_name() {
        let profiles = vec![
            profile("Wrong", r"C:\other\cs2.exe", "cs2"),
            profile("Right", r"C:\games\cs2.exe", "cs2"),
        ];
        let fg = Foreground {
            path: Some(r"C:\Games\CS2.EXE".into()),
            exe: Some("CS2".into()),
            device: None,
        };
        assert_eq!(
            profiles[match_profile(&profiles, &fg).unwrap()].name,
            "Right"
        );
    }

    #[test]
    fn falls_back_to_exe_name() {
        let profiles = vec![profile("CS2", r"C:\games\cs2.exe", "cs2")];
        let fg = Foreground {
            path: Some(r"D:\steam\cs2.exe".into()),
            exe: Some("cs2".into()),
            device: None,
        };
        assert_eq!(profiles[match_profile(&profiles, &fg).unwrap()].name, "CS2");
    }

    #[test]
    fn ignores_self_and_non_matches() {
        let profiles = vec![profile("Self", r"C:\apps\settcolor.exe", "settcolor")];
        let fg = Foreground {
            path: Some(r"C:\apps\settcolor.exe".into()),
            exe: Some("settcolor".into()),
            device: None,
        };
        assert!(match_profile(&profiles, &fg).is_none());
    }

    #[test]
    fn first_match_wins() {
        let profiles = vec![
            profile("First", r"C:\a\game.exe", "game"),
            profile("Second", r"C:\b\game.exe", "game"),
        ];
        let fg = Foreground {
            path: Some(r"C:\x\game.exe".into()),
            exe: Some("game".into()),
            device: None,
        };
        assert_eq!(
            profiles[match_profile(&profiles, &fg).unwrap()].name,
            "First"
        );
    }
}
