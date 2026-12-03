//! Private Client render provider.
//!
//! This is the Client half of the INT-1501 seam. The Platform Engine ships the public
//! catalog metadata and no binary texture/HDR pack; a host attaches an immutable
//! [`RenderProvider`] at session construction. This adapter answers with the frozen,
//! digest-verified resources in `intcad-render-resources`:
//!
//! - `catalog` supplies only the two authored SELENE catalogs; every other kind returns
//!   `None`, so the Engine's public catalog is the fallback.
//! - `asset` returns borrowed embedded bytes for an exact catalog key, never a path.
//! - `has_asset` is a cheap key-only check and never loads, copies, hashes or decodes.
//!
//! The Engine validates the key shape, the advertised size and the catalog digest. The
//! adapter therefore carries data, not policy: it does not decide which surface is
//! usable and it does not infer availability from a compiled feature.

use std::sync::Arc;

use solidcraft_engine::Session;
use solidcraft_engine::render_provider::RenderProvider;

/// Stateless provider over the embedded private pack.
#[derive(Debug, Default, Clone, Copy)]
pub struct PrivateRenderProvider;

impl RenderProvider for PrivateRenderProvider {
    fn catalog(&self, kind: &str) -> Result<Option<(&'static [u8], &'static str)>, String> {
        Ok(intcad_render_resources::catalog(kind))
    }

    fn asset(&self, key: &str) -> Result<Option<&'static [u8]>, String> {
        Ok(intcad_render_resources::asset_bytes(key))
    }

    fn has_asset(&self, key: &str) -> bool {
        intcad_render_resources::has_asset(key)
    }
}

/// The host's single logical source, shared by `Arc` between sessions.
pub fn provider() -> Arc<dyn RenderProvider> {
    Arc::new(PrivateRenderProvider)
}

/// Attach the private pack at a session construction boundary.
///
/// Call this where the host constructs a [`Session`] (first window, a fresh tab or
/// document, scratch/open paths) instead of `Session::default()`. It never mutates
/// design state, and a later `replace_design` retains the receiver's provider.
pub fn attach(session: Session) -> Session {
    session.with_render_provider(provider())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_supplies_only_the_two_frozen_selene_kinds() {
        let provider: Arc<dyn RenderProvider> = provider();
        for kind in ["selene_appearances", "selene_shots"] {
            let (bytes, digest) = provider
                .catalog(kind)
                .unwrap_or_else(|error| panic!("{kind}: {error}"))
                .unwrap_or_else(|| panic!("{kind} is supplied"));
            assert!(bytes.starts_with(b"{"), "{kind} catalog JSON");
            assert_eq!(digest.len(), 64, "{kind} must carry the full manifest digest");
            assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
        }
        for kind in [
            "materials",
            "lighting",
            "environments",
            "surfaces",
            "surface_manifest",
            "hdr",
            "rigs",
            "scenes",
            "quality",
            "capabilities",
        ] {
            assert_eq!(provider.catalog(kind).unwrap(), None, "{kind}");
        }
    }

    #[test]
    fn assets_are_exact_keys_and_the_four_selected_maps_are_distinct() {
        let provider: Arc<dyn RenderProvider> = provider();
        let channels = ["base_color", "normal_open_gl", "roughness", "metallic"];
        let mut maps: Vec<&'static [u8]> = Vec::new();
        for channel in channels {
            let key = format!("SURF-001/{channel}");
            assert!(provider.has_asset(&key), "{key}");
            let bytes = provider
                .asset(&key)
                .unwrap_or_else(|error| panic!("{key}: {error}"))
                .unwrap_or_else(|| panic!("{key} bytes"));
            assert!(!bytes.is_empty(), "{key}");
            assert!(!maps.contains(&bytes), "{key} repeats another channel's bytes");
            maps.push(bytes);
        }
        assert_eq!(maps.len(), 4);
    }

    #[test]
    fn path_like_and_unlisted_keys_are_refused_without_fallback() {
        let provider: Arc<dyn RenderProvider> = provider();
        for key in [
            "../SURF-001/base_color",
            "/tmp/SURF-001/base_color",
            "SURF-001/../base_color",
            "SURF-001\\base_color",
            "SURF-001/height",
            "SURF-999/base_color",
            "HDR-025",
        ] {
            assert!(!provider.has_asset(key), "{key}");
            assert_eq!(provider.asset(key).unwrap(), None, "{key}");
        }
    }

    #[test]
    fn every_frozen_asset_is_visible_to_has_asset_and_asset() {
        let provider: Arc<dyn RenderProvider> = provider();
        let mut count = 0usize;
        for key in intcad_render_resources::asset_keys() {
            count += 1;
            assert!(provider.has_asset(key), "{key}");
            assert!(provider.asset(key).unwrap().is_some(), "{key}");
        }
        assert_eq!(count, intcad_render_resources::FROZEN_ASSET_COUNT);
    }
}
