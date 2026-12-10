# Android host

O alvo Android usa **NativeActivity + Winit** e gera um APK arm64 de diagnóstico.
O entrypoint `android_main` recebe o `AndroidApp` nativo e o entrega ao
construtor do event loop Winit antes de criar a janela.

## Build local

Pré-requisitos: JDK 17+, Android SDK com as plataformas/build-tools 35,
Android NDK 30, Rust e `cargo-ndk`.

```sh
rustup target add aarch64-linux-android
cargo install cargo-ndk --locked
cargo ndk -t arm64-v8a --platform 26 -o android/app/src/main/jniLibs build --locked -p arkeon --lib --release
gradle -p android :app:assembleDebug
```

O APK de debug sai em `android/app/build/outputs/apk/debug/app-debug.apk`.

## Limite funcional

Este APK valida o empacotamento Android, a entrada NativeActivity e a janela
Winit/WGPU. Ele **não carrega uma ROM, não chama `NitroMain` e não executa
Pokémon Platinum**. O runtime interativo do jogo, SaveData, ApplicationManager,
overlays e o ciclo de frames ainda precisam ser ligados antes de uma build
jogável. A CI publica o APK como artefato de diagnóstico, não como release do
jogo.
