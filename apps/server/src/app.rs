//! What llx is to the world outside it: the name its files are kept under and a host is told.

use provider_kit::App;

/// Who calls the providers: attribution, the sign-in pages, the folder sign-ins are saved in.
pub(crate) const APP: App = App {
    name: "llx",
    slug: "llx",
    version: env!("CARGO_PKG_VERSION"),
    site: "https://llx.sh",
};
