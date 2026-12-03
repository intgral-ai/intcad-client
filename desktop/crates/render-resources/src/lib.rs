#[derive(Debug, PartialEq)]
pub enum ReadError {
    UnknownKey,
    TooLarge,
    DigestMismatch,
}

/// Single embedded entry from a trusted, build-time catalog.
pub struct Entry<'a> {
    pub key: &'a str,
    pub bytes: &'a [u8],
    pub sha256: [u8; 32],
}

pub fn read<'a>(catalog: &[Entry<'a>], key: &str, maximum: u64) -> Result<&'a [u8], ReadError> {
    use sha2::{Digest, Sha256};
    let entry = catalog
        .iter()
        .find(|entry| entry.key == key)
        .ok_or(ReadError::UnknownKey)?;
    if entry.bytes.len() as u64 > maximum {
        return Err(ReadError::TooLarge);
    }
    let digest: [u8; 32] = Sha256::digest(entry.bytes).into();
    if digest != entry.sha256 {
        return Err(ReadError::DigestMismatch);
    }
    Ok(entry.bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    // Original one-pixel RGB image, not a frozen product resource.
    const PIXEL: &[u8] = b"P6\n1 1\n255\n\x11\x22\x33";
    const DIGEST: [u8; 32] = [
        0xdb, 0x0b, 0x94, 0xa0, 0xd0, 0x6b, 0x63, 0x5c, 0x5b, 0xc7, 0xeb, 0x13, 0x6e, 0x07, 0x7a,
        0x42, 0xbf, 0xa2, 0x20, 0x1e, 0x55, 0xed, 0x2f, 0x4e, 0x2e, 0x66, 0xa2, 0x8c, 0x51, 0x09,
        0xcb, 0xd0,
    ];
    fn sample() -> Entry<'static> {
        Entry {
            key: "sample/pixel",
            bytes: PIXEL,
            sha256: DIGEST,
        }
    }
    #[test]
    fn exact_key_and_limit() {
        assert_eq!(
            read(&[sample()], "sample/pixel", PIXEL.len() as u64),
            Ok(PIXEL)
        );
    }
    #[test]
    fn no_path_fallback() {
        for k in ["pixel", "sample/../sample/pixel", "Sample/pixel"] {
            assert_eq!(read(&[sample()], k, u64::MAX), Err(ReadError::UnknownKey));
        }
    }
    #[test]
    fn over_limit_by_one() {
        assert_eq!(
            read(&[sample()], "sample/pixel", PIXEL.len() as u64 - 1),
            Err(ReadError::TooLarge)
        );
    }
    #[test]
    fn same_size_tamper() {
        let e = Entry {
            bytes: b"P6\n1 1\n255\n\x11\x22\x34",
            ..sample()
        };
        assert_eq!(
            read(&[e], "sample/pixel", u64::MAX),
            Err(ReadError::DigestMismatch)
        );
    }
}
