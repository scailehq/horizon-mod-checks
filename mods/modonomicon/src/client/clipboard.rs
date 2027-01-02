//! What was copied. Horizon's kit also checks mods as WebAssembly, which has no clipboard. This one always runs as native code.
use mod_api::ClientHost;

pub fn copy(host: &dyn ClientHost, text: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    host.set_clipboard_text(text);
    #[cfg(target_arch = "wasm32")]
    let _ = (host, text);
}

pub fn paste(host: &dyn ClientHost) -> String {
    #[cfg(not(target_arch = "wasm32"))]
    return host.clipboard_text().unwrap_or_default();
    #[cfg(target_arch = "wasm32")]
    {
        let _ = host;
        String::new()
    }
}
