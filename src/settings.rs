//! What Eyesight remembers: a few lines of "name=value" in %APPDATA%\Eyesight\settings.txt.

use std::{env, fs, path::PathBuf};

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    /// Of the window when it is neither maximized nor full screen, in points.
    pub size: [f32; 2],
    pub maximized: bool,
    pub volume: f64,
    /// Where Swipe is, or empty. Without it there is no Send to Swipe button.
    pub swipe: String,
    /// The folder in Swipe that was used last.
    pub swipe_folder: Option<i64>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            size: [1280.0, 720.0],
            maximized: false,
            volume: 100.0,
            swipe: String::new(),
            swipe_folder: None,
        }
    }
}

pub fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("APPDATA")?).join("Eyesight"))
}

impl Settings {
    pub fn load() -> Self {
        folder()
            .and_then(|folder| fs::read_to_string(folder.join("settings.txt")).ok())
            .map_or_else(Self::default, |text| Self::parse(&text))
    }

    pub fn save(&self) {
        let Some(folder) = folder() else { return };
        let text = self.to_text();
        if let Err(error) =
            fs::create_dir_all(&folder).and_then(|()| fs::write(folder.join("settings.txt"), text))
        {
            eprintln!("Could not save the settings: {error}");
        }
    }

    /// Anything missing or unreadable keeps its default.
    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (name, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let number = value
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite());
            match (name, number) {
                ("width", Some(width)) => settings.size[0] = width.clamp(640.0, 16_000.0) as f32,
                ("height", Some(height)) => settings.size[1] = height.clamp(360.0, 16_000.0) as f32,
                ("volume", Some(volume)) => settings.volume = volume.clamp(0.0, 100.0),
                ("swipe", _) => settings.swipe = value.into(),
                ("swipe-folder", _) => settings.swipe_folder = value.parse().ok(),
                ("maximized", _) => settings.maximized = value == "true",
                _ => {}
            }
        }
        settings
    }

    fn to_text(&self) -> String {
        format!(
            "width={}\nheight={}\nmaximized={}\nvolume={}\nswipe={}\nswipe-folder={}\n",
            self.size[0],
            self.size[1],
            self.maximized,
            self.volume,
            self.swipe,
            self.swipe_folder
                .map(|id| id.to_string())
                .unwrap_or_default(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_back_the_same() {
        let settings = Settings {
            size: [900.5, 700.0],
            maximized: true,
            volume: 35.0,
            swipe: "http://server:8000".into(),
            swipe_folder: Some(7),
        };
        assert_eq!(Settings::parse(&settings.to_text()), settings);
    }

    #[test]
    fn survives_nonsense() {
        let text = "width=NaN\nheight=-5\nvolume=900\nmaximized=maybe\nrubbish\n=";
        let settings = Settings::parse(text);
        assert_eq!(settings.size, [1280.0, 360.0]);
        assert_eq!(settings.volume, 100.0);
        assert!(!settings.maximized);
    }
}
