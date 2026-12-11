#[cfg(test)]
mod tests {
    use crate::frequency::*;
    use crate::shift::{decipher as shift_decipher, encipher as shift_encipher};
    use alloc::string::String;
    use alloc::vec::Vec;
    use simbiguity_core::rng::Rng;

    /// *Gitanjali*, poem 27, by Rabindranath Tagore (1912), public domain.
    /// Source: Project Gutenberg eBook #7164 (652 ASCII letters, >= 300 required).
    /// Matches Gutenberg poem 27 verbatim, keeping a plain-ASCII straight
    /// apostrophe (`'`) in stanza 5 ("A moment's flash") instead of U+2019.
    /// This is the Library passage enciphered with `LAMP` in the House of Ambiguity.
    const GITANJALI_27: &str = "\
Light, oh where is the light? Kindle it with the burning fire of desire!
There is the lamp but never a flicker of a flame\u{2014}is such thy fate, my heart? Ah, death were better by far for thee!
Misery knocks at thy door, and her message is that thy lord is wakeful, and he calls thee to the love-tryst through the darkness of night.
The sky is overcast with clouds and the rain is ceaseless. I know not what this is that stirs in me\u{2014}I know not its meaning.
A moment's flash of lightning drags down a deeper gloom on my sight, and my heart gropes for the path to where the music of the night calls me.
Light, oh where is the light! Kindle it with the burning fire of desire! It thunders and the wind rushes screaming through the void. The night is black as a black stone. Let not the hours pass by in the dark. Kindle the lamp of love with thy life.";

    fn random_non_trivial_key(rng: &mut Rng, len: usize) -> String {
        let mut bytes: Vec<u8> = (0..len)
            .map(|_| b'A' + (rng.next_u32() % 26) as u8)
            .collect();
        if bytes.iter().all(|&b| b == b'A') {
            if let Some(first) = bytes.first_mut() {
                *first = b'B';
            }
        }
        bytes.into_iter().map(|b| b as char).collect()
    }

    fn is_rust_literal(token: &str) -> bool {
        let s = token.trim();
        if s.is_empty() {
            return false;
        }
        if s == "true" || s == "false" {
            return true;
        }
        let b = s.as_bytes();
        if b.len() >= 2 && b[0] == b'"' && b[b.len() - 1] == b'"' {
            let mut i = 1usize;
            while i + 1 < b.len() {
                if b[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if b[i] == b'"' {
                    return false;
                }
                i += 1;
            }
            return true;
        }
        if b.len() >= 3 && b[0] == b'\'' && b[b.len() - 1] == b'\'' {
            return true;
        }
        let digits = s
            .strip_prefix('-')
            .or_else(|| s.strip_prefix('+'))
            .unwrap_or(s);
        let mut chars = digits.chars();
        matches!(chars.next(), Some(c) if c.is_ascii_digit())
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
    }

    fn split_top_level_args(inner: &str) -> Vec<&str> {
        let b = inner.as_bytes();
        let mut args = Vec::new();
        let mut start = 0usize;
        let mut depth = 0usize;
        let mut i = 0usize;
        while i < b.len() {
            match b[i] {
                b'"' => {
                    i += 1;
                    while i < b.len() {
                        if b[i] == b'\\' {
                            i += 2;
                            continue;
                        }
                        if b[i] == b'"' {
                            break;
                        }
                        i += 1;
                    }
                }
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth = depth.saturating_sub(1),
                b',' if depth == 0 => {
                    args.push(&inner[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
            i += 1;
        }
        if start <= inner.len() {
            args.push(&inner[start..]);
        }
        args
    }

    fn count_literal_assert_eq(source: &str) -> usize {
        let b = source.as_bytes();
        let mut count = 0usize;
        let mut i = 0usize;
        while i < b.len() {
            // Skip line comments
            if i + 1 < b.len() && b[i] == b'/' && b[i + 1] == b'/' {
                i += 2;
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            // Skip block comments
            if i + 1 < b.len() && b[i] == b'/' && b[i + 1] == b'*' {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(b.len());
                continue;
            }
            // Skip string literals
            if b[i] == b'"' {
                i += 1;
                while i < b.len() {
                    if b[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if b[i] == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
            // Match `assert_eq!` at an identifier boundary
            let at_boundary = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
            if at_boundary && source[i..].starts_with("assert_eq!") {
                let mut j = i + "assert_eq!".len();
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < b.len() && b[j] == b'(' {
                    let arg_start = j + 1;
                    let mut depth = 1usize;
                    j += 1;
                    while j < b.len() && depth > 0 {
                        match b[j] {
                            b'"' => {
                                j += 1;
                                while j < b.len() {
                                    if b[j] == b'\\' {
                                        j += 2;
                                        continue;
                                    }
                                    if b[j] == b'"' {
                                        break;
                                    }
                                    j += 1;
                                }
                            }
                            b'(' => depth += 1,
                            b')' => depth -= 1,
                            _ => {}
                        }
                        j += 1;
                    }
                    if depth == 0 {
                        let inner = &source[arg_start..j - 1];
                        let args = split_top_level_args(inner);
                        if args.len() >= 2 && is_rust_literal(args[0]) && is_rust_literal(args[1]) {
                            count += 1;
                        }
                        i = j;
                        continue;
                    }
                }
            }
            i += 1;
        }
        count
    }

    /// Proves that `letter_counts` tallies ASCII letters into the 26-letter alphabet array regardless of case and leaves absent letters at zero.
    #[test]
    fn test_frequency() {
        let counts = letter_counts("HELLO");
        assert_eq!(counts[7], 1); // H
        assert_eq!(counts[4], 1); // E
        assert_eq!(counts[11], 2); // L
        assert_eq!(counts[14], 1); // O
        assert_eq!(letter_counts("Hello!"), counts);
        assert_eq!(counts.iter().sum::<usize>(), 5);
    }

    /// Proves that the keyword (Vigenere) cipher reproduces the classical textbook example (`ATTACKATDAWN` + `LEMON` -> `LXFOPVEFRNHR`) and deciphers back cleanly.
    #[test]
    fn keyword_cipher_matches_the_textbook_example() {
        let pt = "ATTACKATDAWN";
        let key = "LEMON";
        let ct = crate::keyword::encipher(pt, key).unwrap();
        assert_eq!(ct, "LXFOPVEFRNHR");
        assert_eq!(crate::keyword::decipher(&ct, key).unwrap(), pt);
    }

    /// Proves that a shift of 3 implements the classical Caesar cipher (`HELLO` -> `KHOOR`) and that deciphering with the same shift restores the plaintext.
    #[test]
    fn shift_of_three_is_caesar() {
        let pt = "HELLO";
        let ct = shift_encipher(pt, 3);
        assert_eq!(ct, "KHOOR");
        assert_eq!(shift_decipher(&ct, 3), pt);
    }

    /// Proves that `keyword::decipher` reverses `keyword::encipher` on *Gitanjali* 27 for real, non-trivial (never all-`A`) keys of every supported length from 1 to 20.
    #[test]
    fn decipher_undoes_encipher() {
        let pt = GITANJALI_27;
        let mut rng = Rng::new(20261210);
        for len in 1..=20 {
            let key = random_non_trivial_key(&mut rng, len);
            assert_eq!(key.len(), len);
            assert!(
                key.bytes().any(|b| b != b'A'),
                "generated key of length {len} must not be all A"
            );
            let ct = crate::keyword::encipher(pt, &key).unwrap();
            assert_ne!(
                ct, pt,
                "enciphering with non-trivial key {key} must change the text"
            );
            let pt2 = crate::keyword::decipher(&ct, &key).unwrap();
            assert_eq!(pt, pt2);
        }
    }

    /// Proves that the cited Lewand (2000) English letter frequency table is a valid probability distribution summing to 1.0 within 0.001.
    #[test]
    fn frequency_table_sums_to_one() {
        let f = ENGLISH_FREQUENCIES;
        let sum: f64 = f.iter().sum();
        assert!((sum - 1.0).abs() < 0.001);
    }

    /// Proves both that the English frequency table's squared probabilities sum to ~0.0655 and that `analysis::index_of_coincidence` measures natural English (`GITANJALI_27`) at ~0.06728, well above the 1/26 (~0.0385) random baseline.
    #[test]
    fn english_index_of_coincidence() {
        let sum_sq: f64 = ENGLISH_FREQUENCIES.iter().map(|f| f * f).sum();
        assert!((sum_sq - 0.0655).abs() < 0.0005);

        let ioc = crate::analysis::index_of_coincidence(GITANJALI_27);
        assert!(
            ioc > 0.055,
            "measured English IoC must stay well above the ~0.0385 random baseline, got {ioc}"
        );
        assert!(
            (ioc - 0.06728).abs() < 0.0005,
            "expected GITANJALI_27 IoC near 0.06728 (28558 / 424452), got {ioc}"
        );
    }

    /// Proves that `GITANJALI_27` matches Project Gutenberg eBook #7164 poem 27 punctuation for punctuation (allowing only the documented plain-ASCII straight apostrophe in stanza 5) and contains both corrected em-dash phrases verbatim.
    #[test]
    fn gitanjali_fixture_matches_gutenberg() {
        assert!(
            GITANJALI_27.contains("a flicker of a flame\u{2014}is such thy fate, my heart? Ah, death"),
            "stanza 2 must match Gutenberg #7164 without comma before em dash and with '?' after 'my heart'"
        );
        assert!(
            GITANJALI_27.contains("that stirs in me\u{2014}I know not its meaning."),
            "stanza 4 must match Gutenberg #7164 without comma before em dash"
        );
        assert!(
            !GITANJALI_27.contains(",\u{2014}"),
            "Gutenberg #7164 poem 27 has no comma before an em dash"
        );
        assert!(
            !GITANJALI_27.contains("my heart!"),
            "Gutenberg #7164 poem 27 ends 'my heart?' with a question mark, not an exclamation mark"
        );

        let fixture_punct: Vec<char> = GITANJALI_27
            .chars()
            .filter(|c| !c.is_alphanumeric() && !c.is_whitespace())
            .map(|c| if c == '\'' { '\u{2019}' } else { c })
            .collect();
        let gutenberg_punct: &[char] = &[
            ',', '?', '!', // stanza 1
            '\u{2014}', ',', '?', ',', '!', // stanza 2
            ',', ',', '-', '.', // stanza 3
            '.', '\u{2014}', '.', // stanza 4
            '\u{2019}', ',', '.', // stanza 5
            ',', '!', '!', '.', '.', '.', '.', // stanza 6
        ];
        let max_len = fixture_punct.len().max(gutenberg_punct.len());
        let diff_count = (0..max_len)
            .filter(|&i| fixture_punct.get(i) != gutenberg_punct.get(i))
            .count();
        assert_eq!(
            diff_count, 0,
            "expected 0 punctuation differences from Gutenberg #7164 poem 27, got {diff_count}: fixture={fixture_punct:?} vs gutenberg={gutenberg_punct:?}"
        );
    }

    /// Proves that a 20,000-letter uniform random text has an index of coincidence near 1/26 (~0.0385), establishing the flat baseline of polyalphabetic ciphertext.
    #[test]
    fn random_letters_index_of_coincidence() {
        let mut rng = Rng::new(12345);
        let mut pt = String::with_capacity(20_000);
        for _ in 0..20_000 {
            let idx = (rng.next_u32() % 26) as u8;
            pt.push((b'A' + idx) as char);
        }
        let ioc = crate::analysis::index_of_coincidence(&pt);
        assert!((ioc - 0.0385).abs() < 0.003);
    }

    /// Proves that `estimate_key_length` finds the exact key length 4 when Tagore's *Gitanjali* 27 (>= 300 letters) is enciphered with `LAMP`.
    #[test]
    fn lamp_key_length_is_found() {
        let letter_count = GITANJALI_27
            .bytes()
            .filter(|b| b.is_ascii_alphabetic())
            .count();
        assert!(
            letter_count >= 300,
            "Gitanjali 27 fixture must have at least 300 letters, got {letter_count}"
        );
        let ct = crate::keyword::encipher(GITANJALI_27, "LAMP").unwrap();
        let len = crate::analysis::estimate_key_length(&ct);
        assert_eq!(len, 4);
    }

    /// Proves that `recover_key` deterministically recovers the exact keyword `LAMP` from *Gitanjali* 27 enciphered with `LAMP`, using only ciphertext letter statistics.
    #[test]
    fn lamp_key_is_recovered() {
        let ct = crate::keyword::encipher(GITANJALI_27, "LAMP").unwrap();
        let key = crate::analysis::recover_key(&ct).unwrap();
        assert_eq!(key, "LAMP");
    }

    /// Proves that testing the near-miss key `LAMB` against *Gitanjali* 27 enciphered with `LAMP` gives three columns fitting English (> 0.5) and exposes the wrong fourth letter (`B` < 0.5).
    #[test]
    fn wrong_key_letter_shows_in_column_fit() {
        let ct = crate::keyword::encipher(GITANJALI_27, "LAMP").unwrap();
        let fits = crate::analysis::column_fit(&ct, "LAMB").unwrap();
        assert_eq!(fits.len(), 4);
        let good_cols = fits.iter().filter(|&&f| f > 0.5).count();
        assert_eq!(good_cols, 3);
        assert!(fits[0] > 0.5 && fits[1] > 0.5 && fits[2] > 0.5);
        assert!(
            fits[3] < 0.5,
            "wrong letter B must score below 0.5, got {}",
            fits[3]
        );
    }

    /// Proves the Library puzzle feedback progression on *Gitanjali* 27 enciphered with `LAMP`: `FLAME` fits 0 columns, `LAMB` fits 3, and `LAMP` lifts all 4 columns above 0.5.
    #[test]
    fn column_fit_rises_from_flame_to_lamb_to_lamp() {
        let ct = crate::keyword::encipher(GITANJALI_27, "LAMP").unwrap();
        let flame = crate::analysis::column_fit(&ct, "FLAME").unwrap();
        let lamb = crate::analysis::column_fit(&ct, "LAMB").unwrap();
        let lamp = crate::analysis::column_fit(&ct, "LAMP").unwrap();
        assert_eq!(flame.iter().filter(|&&f| f > 0.5).count(), 0);
        assert_eq!(lamb.iter().filter(|&&f| f > 0.5).count(), 3);
        assert_eq!(lamp.iter().filter(|&&f| f > 0.5).count(), 4);
    }

    /// Proves that spaces, punctuation, and letter casing pass through shift and keyword ciphers untouched while alphabetic characters shift in place.
    #[test]
    fn punctuation_passes_through() {
        let pt = "HELLO, WORLD!";
        let ct = shift_encipher(pt, 3);
        assert_eq!(ct, "KHOOR, ZRUOG!");
        let mixed = "Hello, World!";
        assert_eq!(shift_encipher(mixed, 3), "Khoor, Zruog!");
        let kw_ct = crate::keyword::encipher(mixed, "KEY").unwrap();
        assert_eq!(crate::keyword::decipher(&kw_ct, "KEY").unwrap(), mixed);
        assert!(kw_ct.contains(", ") && kw_ct.ends_with('!'));
    }

    /// Proves that `chi_squared` returns 0.0 on empty counts and assigns far lower error to English prose than to a mono-letter string of the same length.
    #[test]
    fn test_chi_squared() {
        let empty = [0; 26];
        assert_eq!(chi_squared(&empty, 0), 0.0);

        let english_counts = letter_counts(GITANJALI_27);
        let english_total: usize = english_counts.iter().sum();
        let english_chi = chi_squared(&english_counts, english_total);

        let mut all_q = [0usize; 26];
        all_q[16] = english_total;
        let gibberish_chi = chi_squared(&all_q, english_total);
        assert!(english_chi < gibberish_chi * 0.01);
    }

    /// Proves that `english_fit` stays in 0..=1, scores *Gitanjali* 27 high as natural English, and scores its `LAMP`-enciphered ciphertext substantially lower.
    #[test]
    fn test_english_fit() {
        let plain_fit = english_fit(GITANJALI_27);
        let ct = crate::keyword::encipher(GITANJALI_27, "LAMP").unwrap();
        let cipher_fit = english_fit(&ct);
        assert!((0.0..=1.0).contains(&plain_fit));
        assert!((0.0..=1.0).contains(&cipher_fit));
        assert!(plain_fit > 0.8);
        assert!(cipher_fit < plain_fit);
    }

    /// Proves that `count_literal_assert_eq` catches hollow literal-vs-literal assertions while ignoring genuine variable assertions, comments, and string literals.
    #[test]
    fn literal_assert_eq_scanner_detects_hollow_checks() {
        let synthetic = concat!(
            "// assert_eq!(1, 1);\n",
            "let note = \"assert_eq!(2, 2)\";\n",
            "assert_eq!(len, 4);\n",
            "assert_eq!(1, 1);\n",
            "assert_eq!(3, 3, \"pinned\");\n",
            "assert_eq!(\"a\", \"a\");\n",
        );
        assert_eq!(count_literal_assert_eq(synthetic), 3);
    }

    /// Proves that none of the source or test files in `simbiguity-ciphers` contain hollow literal-vs-literal `assert_eq!` assertions.
    #[test]
    fn constant_assertions_in_cipher_tests() {
        let files = [
            include_str!("test_mod.rs"),
            include_str!("analysis.rs"),
            include_str!("frequency.rs"),
            include_str!("keyword.rs"),
            include_str!("shift.rs"),
            include_str!("lib.rs"),
            include_str!("error.rs"),
        ];
        let total: usize = files.iter().map(|src| count_literal_assert_eq(src)).sum();
        assert_eq!(total, 0);
    }
}
