fn main() {
    let ct = "PCUCWNFPCEZZLNBGSSZHCIRTCAZIOLEPPIBGPOXTIYFNNKETWAMXXMZDNNEGLMQNDHALCDMTCNIGYEXGLIISCLZDXXMUPTXETRZTTEPLZWATPLILZISSVFFWTOQLSEFGPHZICTAJQFZDNQUIYIUNFU";
    
    let key_bytes: Vec<u8> = "LAMP".chars().map(|c| c as u8 - b'A').collect();
    let key_len = key_bytes.len();
    let mut fits: Vec<f64> = Vec::with_capacity(key_len);

    let text_letters: String = ct.chars().filter(|c| c.is_ascii_alphabetic()).collect();

    fn letter_counts(text: &str) -> [usize; 26] {
        let mut counts = [0; 26];
        for c in text.chars() {
            if c.is_ascii_alphabetic() {
                let idx = (c.to_ascii_lowercase() as u8 - b'a') as usize;
                counts[idx] += 1;
            }
        }
        counts
    }
    
    pub fn index_of_coincidence(text: &str) -> f64 {
        let counts = letter_counts(text);
        let n: usize = counts.iter().sum();
        if n <= 1 {
            return 0.0;
        }

        let mut sum = 0;
        for &c in &counts {
            sum += c * c.saturating_sub(1);
        }

        (sum as f64) / ((n * (n - 1)) as f64)
    }

    pub fn estimate_key_length(text: &str) -> usize {
        let ioc = index_of_coincidence(text);
        let eng_ioc = 0.0655;
        let rand_ioc = 1.0 / 26.0;

        let letters: usize = text.chars().filter(|c| c.is_ascii_alphabetic()).count();
        if letters <= 1 {
            return 1;
        }

        let num = letters as f64 * (eng_ioc - rand_ioc);
        let den = (letters - 1) as f64 * ioc - rand_ioc * letters as f64 + eng_ioc;

        if den <= 0.0 {
            return 20; // max bounded len
        }

        let kp = num / den;
        ((kp + 0.5) as usize).clamp(1, 20)
    }
    
    println!("Len: {}", estimate_key_length(ct));
}
