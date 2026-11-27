//! User settings: `settings.json` in the app config dir. Every key is optional;
//! missing or out-of-range values fall back to the defaults.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::{fs, io};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub font_family: String,
    pub font_size: f64,
    pub tab_width: usize,
    pub theme: Theme,
    pub agent_command: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            font_family: "Iosevka, JetBrains Mono, SF Mono, Menlo, Consolas, monospace".into(),
            font_size: 13.0,
            tab_width: 4,
            theme: Theme::Dark,
            agent_command: "claude".into(),
        }
    }
}

/// Parses settings JSON. Unknown keys are ignored, numbers are clamped.
pub fn parse(text: &str) -> Result<Settings, String> {
    let mut s: Settings = serde_json::from_str(text).map_err(|e| e.to_string())?;
    s.tab_width = s.tab_width.clamp(1, 16);
    s.font_size = s.font_size.clamp(6.0, 72.0);
    if s.agent_command.trim().is_empty() {
        s.agent_command = "claude".into();
    }
    Ok(s)
}

/// Reads settings from `path`. A missing file means defaults.
pub fn load(path: &Path) -> Result<Settings, String> {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Writes the defaults to `path` if no file is there yet, so it can be opened and edited.
pub fn ensure(path: &Path) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(&Settings::default()).expect("settings serialize");
    fs::write(path, json + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_object_is_defaults() {
        let s = parse("{}").unwrap();
        assert_eq!(s, Settings::default());
        assert!(s.font_family.starts_with("Iosevka"));
    }

    #[test]
    fn partial_file_keeps_other_defaults() {
        let s = parse(
            r#"{ "tabWidth": 2, "theme": "light", "agentCommand": "claude --model sonnet" }"#,
        )
        .unwrap();
        assert_eq!(s.tab_width, 2);
        assert_eq!(s.theme, Theme::Light);
        assert_eq!(s.font_size, 13.0);
        assert_eq!(s.agent_command, "claude --model sonnet");
    }

    #[test]
    fn unknown_keys_are_ignored() {
        assert_eq!(
            parse(r#"{ "wordWrap": true }"#).unwrap(),
            Settings::default()
        );
    }

    #[test]
    fn out_of_range_numbers_are_clamped() {
        let s = parse(r#"{ "tabWidth": 0, "fontSize": 500 }"#).unwrap();
        assert_eq!(s.tab_width, 1);
        assert_eq!(s.font_size, 72.0);
        let s = parse(r#"{ "tabWidth": 99, "fontSize": 1 }"#).unwrap();
        assert_eq!(s.tab_width, 16);
        assert_eq!(s.font_size, 6.0);
    }

    #[test]
    fn invalid_json_is_an_error_naming_the_problem() {
        let err = parse(r#"{ "theme": "blue" }"#).unwrap_err();
        assert!(err.contains("blue"), "{err}");
        assert!(parse("{ nope").is_err());
    }

    #[test]
    fn missing_file_is_defaults_and_ensure_writes_them() {
        let dir = std::env::temp_dir().join(format!("hyper-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(load(&path).unwrap(), Settings::default());

        ensure(&path).unwrap();
        assert_eq!(load(&path).unwrap(), Settings::default());

        // ensure never overwrites an existing file
        fs::write(&path, r#"{ "tabWidth": 8 }"#).unwrap();
        ensure(&path).unwrap();
        assert_eq!(load(&path).unwrap().tab_width, 8);
        fs::remove_dir_all(&dir).unwrap();
    }
}
