fn main() {
    let pt = "ITWASABRIGHTCOLDDAYINAPRILANDTHECLOCKSWERESTRIKINGTHIRTEENWINSTONSMITHHISCHINNUZZLEDINTOHISBREASTINANEFFORTTOESCAPETHEVILEWINDSLIPPEDQUICKLYTHROUGHTHEGLASSdoorsoFVICTORYMANSIONSTHOUGHNOTQUICKLYENOUGHTOPREVENTASWIRLOFGRITTYDUSTFROMENTERINGALONGWITHHIM";
    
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
    
    let key = b"LAMP";
    let mut ct = String::new();
    let mut idx = 0;
    for c in pt.chars() {
        if c.is_ascii_alphabetic() {
            let base = if c.is_ascii_lowercase() { b'a' } else { b'A' };
            let shift = key[idx % key.len()] - b'A';
            let shifted = (c as u8 - base + shift) % 26 + base;
            ct.push(shifted as char);
            idx += 1;
        }
    }
    
    let counts = letter_counts(&ct);
    let n: usize = counts.iter().sum();
    let mut sum = 0;
    for &c in &counts {
        sum += c * c.saturating_sub(1);
    }
    let ioc = (sum as f64) / ((n * (n - 1)) as f64);
    println!("IOC: {}", ioc);
    
    let eng_ioc = 0.0655;
    let rand_ioc = 1.0 / 26.0;
    let num = eng_ioc - rand_ioc;
    let den = ioc - rand_ioc;
    let kp = num / den;
    let len = ((kp + 0.5) as usize).clamp(1, 20);
    println!("kp: {}, len: {}", kp, len);
}
