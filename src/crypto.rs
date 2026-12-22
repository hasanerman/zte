use sha2::{Digest, Sha256};

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

pub fn sha256(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

pub fn login_hash(password: &str, ld: &str) -> String {
    sha256(format!("{}{ld}", sha256(password.as_bytes())).as_bytes())
}

pub fn write_token(wa_inner_version: &str, cr_version: &str, rd: &str) -> String {
    let versions = sha256(format!("{wa_inner_version}{cr_version}").as_bytes());
    sha256(format!("{versions}{rd}").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_upper_case() {
        assert_eq!(
            sha256(b"abc"),
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        );
    }

    #[test]
    fn nonce_goes_after_the_inner_hash() {
        let inner = sha256(b"p");
        assert_eq!(login_hash("p", "n"), sha256(format!("{inner}n").as_bytes()));
        let inner = sha256(b"ab");
        assert_eq!(write_token("a", "b", "r"), sha256(format!("{inner}r").as_bytes()));
    }
}
