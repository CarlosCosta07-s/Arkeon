//! Entrada nativa Android do Arkeon.
//!
//! Esta camada inicia somente a janela host de diagnóstico. O runtime de
//! Pokémon Platinum ainda não está conectado ao event loop.

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
mod android_entry {
    use arkeon_platform_host::{AndroidApp, WindowHost};

    /// Entry point chamado pela NativeActivity por meio do android-activity/Winit.
    #[unsafe(no_mangle)]
    pub fn android_main(android_app: AndroidApp) {
        let result = WindowHost::with_android_app(256, 384, android_app).and_then(WindowHost::run);

        if let Err(error) = result {
            eprintln!("Arkeon Android host: {error}");
        }
    }
}
