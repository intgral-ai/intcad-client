//! Bounded admission for the private, frozen render resources.
//!
//! This crate is a private Client carrier (`publish = false`). It holds the exact
//! 216 binary render resources and the two SELENE authoring catalogs that the
//! user dispositioned for private desktop distribution. It does **not** connect
//! those bytes to the pinned Platform Engine: the Engine's built-in asset path is
//! private and the published pin has no `bundled-render-library` feature. See
//! `desktop/PRIVATE-RENDER-RESOURCES.md` for the measured interface gap.
//!
//! `read` treats a key as an exact catalog key, never a filesystem path, and
//! re-checks the published SHA-256 on every read.

mod generated;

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

/// Bounds copied from the frozen Engine call sites.
///
/// `render.library.preview` admits its base-color map at 2 MiB
/// (`library.rs:285` in the frozen Engine); texture binding and HDR capture
/// admit at 16 MiB (`library.rs:327` and `solidcraft_render::lighting::MAX_HDR_BYTES`).
/// They are kept here only as caller-facing values; this crate makes no claim
/// that the pinned Engine consumes them.
pub const MAX_PREVIEW_TEXTURE_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_TEXTURE_BIND_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_HDR_BYTES: u64 = 16 * 1024 * 1024;

/// The frozen SELENE catalogs are 139,508 and 69,178 bytes; the same 16 MiB
/// ceiling as the other authored catalogs is deliberately generous and bounded.
pub const MAX_SELENE_CATALOG_BYTES: u64 = 16 * 1024 * 1024;

pub const FROZEN_ASSET_COUNT: usize = 216;
pub const FROZEN_SELENE_CATALOG_COUNT: usize = 2;

/// Read one frozen asset by its exact frozen key.
///
/// The returned slice is the embedded resource; it is not copied and it is not
/// a public export. Callers must pass the Engine-equivalent maximum for their
/// operation.
pub fn asset(key: &str, maximum: u64) -> Result<&'static [u8], ReadError> {
    read(generated::ASSETS, key, maximum)
}

/// Read one frozen SELENE authoring catalog by its frozen catalog kind.
///
/// Only `selene_appearances` and `selene_shots` exist here. The other catalog
/// kinds remain Platform metadata; they are neither copied nor shadowed.
pub fn selene_catalog(kind: &str) -> Result<&'static str, CatalogError> {
    let bytes =
        read(generated::CATALOGS, kind, MAX_SELENE_CATALOG_BYTES).map_err(CatalogError::Read)?;
    std::str::from_utf8(bytes).map_err(|_| CatalogError::NotUtf8)
}

#[derive(Debug, PartialEq)]
pub enum CatalogError {
    Read(ReadError),
    NotUtf8,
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

    #[test]
    fn frozen_catalog_is_exactly_the_dispositioned_set() {
        assert_eq!(generated::ASSETS.len(), FROZEN_ASSET_COUNT);
        let mut hdr = 0;
        let mut textures = 0;
        let mut keys = std::collections::BTreeSet::new();
        for entry in generated::ASSETS {
            assert!(keys.insert(entry.key), "duplicate frozen key {}", entry.key);
            if let Some(id) = entry.key.strip_prefix("HDR-") {
                assert_eq!(id.len(), 3, "HDR key {}", entry.key);
                assert!(
                    id.bytes().all(|b| b.is_ascii_digit()),
                    "HDR key {}",
                    entry.key
                );
                hdr += 1;
            } else if let Some((id, channel)) = entry.key.split_once('/') {
                assert!(id.starts_with("SURF-"), "surface key {}", entry.key);
                assert!(
                    matches!(
                        channel,
                        "base_color" | "normal_open_gl" | "roughness" | "metallic"
                    ),
                    "unexpected texture channel in {}",
                    entry.key
                );
                textures += 1;
            } else {
                panic!("unexpected frozen key {}", entry.key);
            }
        }
        assert_eq!((hdr, textures), (24, 192));
    }

    #[test]
    fn every_frozen_asset_is_readable_at_its_exact_length_and_digest() {
        for entry in generated::ASSETS {
            let bytes = asset(entry.key, entry.bytes.len() as u64)
                .unwrap_or_else(|error| panic!("{}: {error:?}", entry.key));
            assert_eq!(bytes, entry.bytes);
            assert_eq!(
                asset(entry.key, entry.bytes.len() as u64 - 1),
                Err(ReadError::TooLarge),
                "{} did not enforce its own length bound",
                entry.key
            );
        }
    }

    #[test]
    fn frozen_engine_bounds_accept_the_admitted_resources() {
        assert!(asset("SURF-001/base_color", MAX_PREVIEW_TEXTURE_BYTES).is_ok());
        assert!(asset("SURF-001/normal_open_gl", MAX_TEXTURE_BIND_BYTES).is_ok());
        assert!(asset("HDR-001", MAX_HDR_BYTES).is_ok());
    }

    #[test]
    fn path_like_and_unlisted_keys_are_unknown() {
        for key in [
            "../SURF-001/base_color",
            "SURF-001/../base_color",
            "SURF-001/height",
            "SURF-999/base_color",
            "HDR-025",
            "hdr-001",
            "SURF-001/Base_Color",
            "selene_appearances",
        ] {
            assert_eq!(asset(key, u64::MAX), Err(ReadError::UnknownKey), "{key}");
        }
    }

    #[test]
    fn only_the_two_frozen_selene_catalogs_are_present() {
        assert_eq!(generated::CATALOGS.len(), FROZEN_SELENE_CATALOG_COUNT);
        let appearances = selene_catalog("selene_appearances").expect("frozen appearance catalog");
        let shots = selene_catalog("selene_shots").expect("frozen shots catalog");
        assert!(appearances.starts_with('{'));
        assert!(shots.starts_with('{'));
        assert!(appearances.contains("\"items\": ["));
        assert!(shots.contains("\"items\": ["));
        for kind in [
            "materials",
            "environments",
            "lighting",
            "scenes",
            "capabilities",
        ] {
            assert_eq!(
                selene_catalog(kind),
                Err(CatalogError::Read(ReadError::UnknownKey)),
                "{kind} must not be shadowed or copied"
            );
        }
    }

    #[test]
    fn catalog_reads_are_digest_checked_and_bounded() {
        for entry in generated::CATALOGS {
            assert_eq!(
                read(generated::CATALOGS, entry.key, MAX_SELENE_CATALOG_BYTES),
                Ok(entry.bytes)
            );
            assert_eq!(
                read(generated::CATALOGS, entry.key, entry.bytes.len() as u64 - 1),
                Err(ReadError::TooLarge)
            );
        }
    }
}
