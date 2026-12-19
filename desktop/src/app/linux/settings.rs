//! The user's choices: lines of `name=value` in ~/.config/ovoz/settings.

use std::path::PathBuf;

fn config_dir() -> PathBuf {
    let set = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    set.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"))
}

fn settings_file() -> PathBuf {
    config_dir().join("ovoz/settings")
}

fn autostart_file() -> PathBuf {
    config_dir().join("autostart/ovoz.desktop")
}

fn write(path: PathBuf, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, text)
}

fn all() -> Vec<(String, String)> {
    let text = std::fs::read_to_string(settings_file()).unwrap_or_default();
    text.lines().filter_map(|line| line.split_once('=')).map(|(n, v)| (n.trim().into(), v.trim().into())).collect()
}

pub fn get(name: &str) -> Option<String> {
    all().into_iter().find(|(n, _)| n == name).map(|(_, value)| value)
}

pub fn set(name: &str, value: &str) {
    let mut settings = all();
    settings.retain(|(n, _)| n != name);
    settings.push((name.into(), value.into()));
    _ = write(settings_file(), &settings.iter().map(|(n, v)| format!("{n}={v}\n")).collect::<String>());
}

pub fn starts_at_login() -> bool {
    autostart_file().exists()
}

pub fn set_start_at_login(on: bool) -> Result<(), String> {
    let result = if on {
        let program = std::env::current_exe().unwrap_or_default();
        let entry = format!("[Desktop Entry]\nType=Application\nName=Ovoz\nExec=\"{}\"\nIcon=ovoz\n", program.display());
        write(autostart_file(), &entry)
    } else {
        std::fs::remove_file(autostart_file())
    };
    result.map_err(|e| e.to_string())
}
