#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${ANDROID_HOME:?Android SDK required}"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358"
llvm="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$llvm/aarch64-linux-android28-clang"
export CC_aarch64_linux_android="$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"
export AR_aarch64_linux_android="$llvm/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS='-C link-arg=-Wl,-z,max-page-size=16384'
rustup target add aarch64-linux-android
cargo build --locked -j 2 --release -p phemeral-ffi --lib --target aarch64-linux-android
cargo run --locked -j 2 -p phemeral-ffi --features bindgen --bin uniffi-bindgen -- \
  generate --library target/aarch64-linux-android/release/libphemeral_ffi.so \
  --language kotlin --config crates/phemeral-ffi/uniffi.toml \
  --out-dir clients/android/app/build/generated/uniffi --no-format
mkdir -p clients/android/app/build/generated/jniLibs/arm64-v8a
cp target/aarch64-linux-android/release/libphemeral_ffi.so \
  clients/android/app/build/generated/jniLibs/arm64-v8a/
