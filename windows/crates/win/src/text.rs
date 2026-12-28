//! Comparing text the way a person searching would.

use windows::Win32::Globalization::{FoldStringW, MAP_COMPOSITE, MAP_FOLDCZONE};

/// `text` with capitals, accents and wide letters made plain: "Café" and "ｃａｆｅ" give "cafe".
pub fn fold(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let how = MAP_COMPOSITE | MAP_FOLDCZONE;
    let plain = unsafe {
        let length = FoldStringW(how, &wide, None);
        let mut buffer = vec![0u16; length.max(0) as usize];
        let length = FoldStringW(how, &wide, Some(&mut buffer));
        String::from_utf16_lossy(&buffer[..length.max(0) as usize])
    };
    // 0: Windows couldn't.
    let plain = if plain.is_empty() { text } else { &plain };
    plain.chars().filter(|c| !('\u{300}'..='\u{36F}').contains(c)).flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::fold;

    #[test]
    fn plain_letters() {
        for (text, plain) in [("Café", "cafe"), ("ÀÉÎõü", "aeiou"), ("ＡＢＣ１", "abc1"), ("微信", "微信"), ("Notes", "notes"), ("", ""), ("ПРИВЕТ", "привет")] {
            assert_eq!(fold(text), plain, "{text}");
        }
    }
}
