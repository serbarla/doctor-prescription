use std::sync::LazyLock;

#[cfg(not(feature = "desktop"))]
use dioxus::prelude::*;

macro_rules! brand_asset {
    ($name:ident, $path:literal, $mime:literal, $suffix:literal) => {
        pub(crate) static $name: LazyLock<String> = LazyLock::new(|| {
            #[cfg(feature = "desktop")]
            {
                use base64::{engine::general_purpose::STANDARD, Engine as _};
                let bytes = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), $path));
                let mut url = String::from(concat!("data:", $mime, ";base64,"));
                STANDARD.encode_string(bytes, &mut url);
                url.push_str($suffix);
                url
            }
            #[cfg(not(feature = "desktop"))]
            {
                format!("{}{}", asset!($path), $suffix)
            }
        });
    };
}

brand_asset!(FAVICON, "/assets/intermed-favicon.ico", "image/x-icon", "");
brand_asset!(
    FAVICON_SVG,
    "/assets/intermed-favicon.svg",
    "image/svg+xml",
    ""
);
brand_asset!(
    SPLASH,
    "/assets/intermed-cream-splash-colored.svg",
    "image/svg+xml",
    ""
);
brand_asset!(
    WORDMARK,
    "/assets/logo-intermed-transparent-color.svg",
    "image/svg+xml",
    "#svgView(viewBox(224,640,1100,180))"
);
brand_asset!(
    COLOR,
    "/assets/logo-intermed-transparent-color.svg",
    "image/svg+xml",
    ""
);
brand_asset!(
    BLACK,
    "/assets/logo-intermed-transparent-black.svg",
    "image/svg+xml",
    ""
);
brand_asset!(
    WHITE,
    "/assets/logo-intermed-transparent-white.svg",
    "image/svg+xml",
    ""
);
