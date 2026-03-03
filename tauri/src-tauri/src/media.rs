// src-tauri/src/media.rs
use enigo::{Direction, Enigo, Key, Keyboard, Settings};

fn with_enigo<F>(f: F) -> Result<(), String>
where
    F: FnOnce(&mut Enigo) -> Result<(), enigo::InputError>,
{
    let settings = Settings::default();
    let mut enigo = Enigo::new(&settings).map_err(|e| format!("Enigo init failed: {e:?}"))?;
    f(&mut enigo).map_err(|e| format!("Enigo input failed: {e:?}"))?;
    Ok(())
}

fn send_key(key: Key) -> Result<(), String> {
    // Enigo click is down+up, so you’re not “stuck key-down”.
    with_enigo(|e| e.key(key, Direction::Click))
}

pub fn play_pause() -> Result<(), String> {
    send_key(Key::MediaPlayPause)
}

pub fn next_track() -> Result<(), String> {
    send_key(Key::MediaNextTrack)
}

pub fn prev_track() -> Result<(), String> {
    send_key(Key::MediaPrevTrack)
}

pub fn volume_up() -> Result<(), String> {
    send_key(Key::VolumeUp)
}

pub fn volume_down() -> Result<(), String> {
    send_key(Key::VolumeDown)
}

pub fn volume_mute() -> Result<(), String> {
    send_key(Key::VolumeMute)
}

pub fn keypress_any(key: &str) -> Result<(), String> {
    let s = key.trim();
    if s.is_empty() {
        return Err("empty key".to_string());
    }

    // Support "Shift+N" (and similar) as a safe, limited combo format.
    // Format: "Shift+X" where X is a single ASCII letter.
    let lower = s.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("shift+") {
        if rest.len() == 1 {
            let ch = rest.chars().next().unwrap();
            if ch.is_ascii_alphabetic() {
                return with_enigo(|e| {
                    e.key(Key::Shift, Direction::Press)?;
                    e.text(&ch.to_string())?;
                    e.key(Key::Shift, Direction::Release)
                });
            }
        }
        return Err(format!("unsupported key combo: {key}"));
    }

    if s.len() == 1 {
        let ch = s.chars().next().unwrap();
        return with_enigo(|e| e.text(&ch.to_string()));
    }

    match lower.as_str() {
        "enter" => send_key(Key::Return),
        "tab" => send_key(Key::Tab),
        "space" => send_key(Key::Space),
        "esc" | "escape" => send_key(Key::Escape),
        "backspace" => send_key(Key::Backspace),
        "up" => send_key(Key::UpArrow),
        "down" => send_key(Key::DownArrow),
        "left" => send_key(Key::LeftArrow),
        "right" => send_key(Key::RightArrow),
        _ => Err(format!("unsupported key: {key}")),
    }
}