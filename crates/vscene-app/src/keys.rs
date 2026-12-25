//! Names the keys that Windows reports, in the way hotkeys are written.
//!
//! egui cannot tell the number pad from the digits above the letters and does not know the
//! Windows key, so hotkeys are recorded from the events of the window.

use winit::keyboard::{Key, KeyCode, ModifiersState, PhysicalKey};

pub fn modifiers(state: ModifiersState) -> u32 {
    let flag = |on: bool, value: u32| if on { value } else { 0 };
    flag(state.alt_key(), 1) | flag(state.control_key(), 2) | flag(state.shift_key(), 4) | flag(state.super_key(), 8)
}

pub fn is_modifier(key: PhysicalKey) -> bool {
    use KeyCode::*;
    let PhysicalKey::Code(code) = key else { return false };
    matches!(code, ControlLeft | ControlRight | AltLeft | AltRight | ShiftLeft | ShiftRight | SuperLeft | SuperRight)
}

/// `label` is what the key types without any modifier. Windows identifies letters by it.
pub fn name(label: &Key, physical: PhysicalKey) -> Option<String> {
    use KeyCode::*;
    let PhysicalKey::Code(code) = physical else { return None };
    let named = match code {
        ArrowLeft => "Left",
        ArrowRight => "Right",
        ArrowUp => "Up",
        ArrowDown => "Down",
        NumpadAdd => "NumPlus",
        NumpadSubtract => "NumMinus",
        NumpadMultiply => "NumMultiply",
        NumpadDivide => "NumDivide",
        NumpadDecimal => "NumDecimal",
        NumpadEnter => "Enter",
        Pause | ScrollLock | Backspace | Tab | Enter | Space | PageUp | PageDown | End | Home | Insert | Delete => {
            return Some(format!("{code:?}"));
        }
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.into());
    }
    let text = format!("{code:?}");
    if let Some(digit) = text.strip_prefix("Numpad").filter(|d| d.len() == 1) {
        return Some(format!("Num{digit}"));
    }
    if let Some(digit) = text.strip_prefix("Digit") {
        return Some(digit.into());
    }
    if text.strip_prefix('F').is_some_and(|n| n.parse::<u32>().is_ok_and(|n| n <= 24)) {
        return Some(text);
    }
    if let Key::Character(c) = label {
        match c.as_str() {
            "+" => return Some("Plus".into()),
            "-" => return Some("Minus".into()),
            "," => return Some("Comma".into()),
            "." => return Some("Period".into()),
            c if c.len() == 1 && c.as_bytes()[0].is_ascii_alphabetic() => return Some(c.to_uppercase()),
            _ => {}
        }
    }
    // Layouts without Latin letters still use these key codes.
    let foreign = matches!(label, Key::Character(c) if c.chars().all(|c| c.is_alphabetic() && c > '\u{24f}'));
    text.strip_prefix("Key").filter(|_| foreign).map(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_a_valid_hotkey() {
        use KeyCode::*;
        let name = |label: &str, code| name(&Key::Character(label.into()), PhysicalKey::Code(code));
        for (label, code, expected) in [
            ("p", KeyP, "P"),
            // On a German keyboard.
            ("z", KeyY, "Z"),
            ("+", BracketRight, "Plus"),
            // On a French and a Russian one.
            ("&", Digit1, "1"),
            ("й", KeyQ, "Q"),
            ("7", Numpad7, "Num7"),
            ("", F13, "F13"),
            ("", ArrowUp, "Up"),
            ("", PageDown, "PageDown"),
            ("", NumpadEnter, "Enter"),
            ("", Pause, "Pause"),
            (",", Comma, "Comma"),
        ] {
            let got = name(label, code).unwrap();
            assert_eq!(got, expected);
            vscene_core::hotkey::parse(&format!("Ctrl+{got}")).unwrap();
        }
        assert_eq!(name("ö", Semicolon), None);
        assert_eq!(name("", Escape), None);
        assert!(is_modifier(PhysicalKey::Code(AltRight)));
    }
}
