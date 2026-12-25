//! The only file of the interface that opens something outside the app: the address of a link, after the
//! core checks it (docs/spec.md, section 4.3). `tests/boundary.rs` checks that.

use gpui::App;

/// `false` when the address does not open.
pub fn open(address: &str, cx: &App) -> bool {
    let address = readtree_core::web_address(address);
    if let Some(address) = &address {
        cx.open_url(address);
    }
    address.is_some()
}
