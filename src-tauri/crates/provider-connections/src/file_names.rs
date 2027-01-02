//! Which names a file may have when a name is proposed or chosen for it.
//!
//! Gmail, a browser form, a saved copy and the document store all take a name
//! which this rule allows. Names of files saved before are judged by each of
//! them as they were.

/// The longest name, ending included: a browser form counts UTF-16 units and
/// a file system counts bytes.
const LONGEST_NAME_UNITS: usize = 120;
const LONGEST_NAME_BYTES: usize = 255;

/// A character which changes the direction of the text around it.
pub fn sets_direction(character: char) -> bool {
    matches!(
        character,
        '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

/// A character which no chosen name may hold.
pub fn forbidden(character: char) -> bool {
    character.is_control()
        || sets_direction(character)
        || matches!(
            character,
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | ';' | '\u{2028}' | '\u{2029}'
        )
}

/// Whether Windows reads the name as a device: what stands before the first
/// dot decides, whatever follows it.
pub fn names_a_device(name: &str) -> bool {
    let first = name.split('.').next().unwrap_or_default();
    let first = first.trim_end_matches(' ').to_ascii_uppercase();
    if matches!(
        first.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    first
        .strip_prefix("COM")
        .or_else(|| first.strip_prefix("LPT"))
        .is_some_and(|port| {
            let mut port = port.chars();
            matches!(port.next(), Some('0'..='9' | '¹' | '²' | '³')) && port.next().is_none()
        })
}

/// Whether a name is short enough for every place which takes it.
pub fn fits(name: &str) -> bool {
    name.len() <= LONGEST_NAME_BYTES && name.encode_utf16().count() <= LONGEST_NAME_UNITS
}

/// The one rule for a chosen name, its ending included.
pub fn allowed(name: &str) -> bool {
    !name.is_empty()
        && fits(name)
        && !name.starts_with(['.', ' '])
        && !name.ends_with(['.', ' '])
        && !name.chars().any(forbidden)
        && !names_a_device(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_in_any_script_is_allowed_up_to_the_limits() {
        for name in [
            "Maria-Rossi-CV.pdf",
            "Curr\u{ed}culo final (2).docx",
            "\u{645}\u{631}\u{6cc}\u{645}\u{200c}\u{647}\u{627}-CV.pdf",
            "\u{5c71}\u{7530}-CV.pdf",
            "CONSTANCE-CV.pdf",
            "COM10.pdf",
        ] {
            assert!(allowed(name), "an ordinary name");
        }
        for (character, longest) in [("a", 116), ("\u{628}", 116), ("\u{5c71}", 83)] {
            assert!(allowed(&format!("{}.pdf", character.repeat(longest))));
            assert!(!allowed(&format!("{}.pdf", character.repeat(longest + 1))));
        }
    }

    #[test]
    fn a_name_which_some_place_would_refuse_or_misread_is_not_allowed() {
        for sign in "<>:\"/\\|?*;\r\n\t\0\u{85}\u{2028}\u{2029}".chars() {
            assert!(!allowed(&format!("a{sign}b.pdf")), "{sign:?}");
        }
        for sign in "\u{61c}\u{200e}\u{200f}\u{202a}\u{202e}\u{2066}\u{2069}".chars() {
            assert!(!allowed(&format!("a{sign}b.pdf")), "{sign:?}");
        }
        for name in [
            "",
            ".pdf",
            " a.pdf",
            "a.pdf ",
            "a.",
            "con",
            "Con.pdf",
            "NUL .pdf",
            "com1.final.pdf",
            "LPT\u{b9}.pdf",
        ] {
            assert!(!allowed(name), "{name:?}");
        }
    }
}
