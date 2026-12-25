//! Parses hotkeys such as `Ctrl+Alt+P` into Win32 modifier flags and virtual key codes.

use anyhow::{bail, ensure, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    /// `MOD_ALT` = 1, `MOD_CONTROL` = 2, `MOD_SHIFT` = 4, `MOD_WIN` = 8.
    pub modifiers: u32,
    pub key: u32,
}

pub fn parse_optional(s: &str) -> Result<Option<Hotkey>> {
    if s.trim().is_empty() {
        return Ok(None);
    }
    parse(s).map(Some)
}

pub fn parse(s: &str) -> Result<Hotkey> {
    let mut modifiers = 0;
    let mut key = None;
    for part in s.split('+').map(|p| p.trim().to_uppercase()) {
        match part.as_str() {
            "ALT" => modifiers |= 1,
            "CTRL" | "STRG" | "CONTROL" => modifiers |= 2,
            "SHIFT" => modifiers |= 4,
            "WIN" => modifiers |= 8,
            other => {
                ensure!(key.is_none(), "hotkey {s:?} has more than one key");
                key = Some(match other.as_bytes() {
                    [c @ (b'A'..=b'Z' | b'0'..=b'9')] => u32::from(*c),
                    [b'F', rest @ ..] => match std::str::from_utf8(rest)?.parse::<u32>() {
                        Ok(n @ 1..=24) => 0x6F + n,
                        _ => bail!("unknown key {other:?} in hotkey {s:?}"),
                    },
                    _ => bail!("unknown key {other:?} in hotkey {s:?} (use A-Z, 0-9 or F1-F24)"),
                });
            }
        }
    }
    let Some(key) = key else { bail!("hotkey {s:?} has no key") };
    ensure!(modifiers != 0 || key >= 0x70, "hotkey {s:?} needs a modifier such as Ctrl or Alt");
    Ok(Hotkey { modifiers, key })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        assert_eq!(parse("Ctrl+Alt+P").unwrap(), Hotkey { modifiers: 3, key: 0x50 });
        assert_eq!(parse("strg + f12").unwrap(), Hotkey { modifiers: 2, key: 0x7B });
        assert_eq!(parse("F1").unwrap(), Hotkey { modifiers: 0, key: 0x70 });
        for bad in ["A", "Ctrl", "Ctrl+A+B", "Ctrl+F25", "Ctrl+Ä", "Ctrl++"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert_eq!(parse_optional(" ").unwrap(), None);
    }
}
