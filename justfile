debug := '0'
vendor := '0'
target := if debug == '1' { 'debug' } else { 'release' }
vendor_args := if vendor == '1' { '--frozen --offline' } else { '' }
debug_args := if debug == '1' { '' } else { '--release' }
cargo_args := vendor_args + ' ' + debug_args

# The app's version, from the workspace Cargo.toml.
version := `sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1`

# Android: 64-bit ARM only, Android 8.0 and newer (minSdk in android/app/build.gradle.kts).
abi := 'arm64-v8a'
platform := '26'
jnilibs := 'android/app/src/main/jniLibs'
ublock-dir := 'android/app/src/main/assets/extensions/ublock'
gradle-task := if debug == '1' { 'assembleDebug' } else { 'assembleRelease' }
apk-path := if debug == '1' { 'android/app/build/outputs/apk/debug/app-debug.apk' } else { 'android/app/build/outputs/apk/release/app-release-unsigned.apk' }

default: build-android

# Compiles the Rust workspace for this machine with debug profile
build-debug *args:
    cargo build {{ args }}

# Compiles the Rust workspace for this machine with release profile
build-release *args: (build-debug '--release' args)

# Compile with a vendored tarball
build-vendored *args: vendor-extract (build-release '--frozen --offline' args)

# Builds libsabi_core.so for Android into the app's jniLibs (needs cargo-ndk and ANDROID_NDK_HOME)
build-android *args:
    cargo ndk -t {{ abi }} --platform {{ platform }} -o {{ jnilibs }} build {{ cargo_args }} -p sabi-resonance-jni {{ args }}

# Downloads the newest uBlock Origin Firefox build into the app's assets
ublock:
    #!/usr/bin/env bash
    set -euo pipefail
    auth=()
    if [ -n "${GH_TOKEN:-}" ]; then auth=(-H "Authorization: Bearer $GH_TOKEN"); fi
    urls=$(curl -fsSL "${auth[@]}" https://api.github.com/repos/gorhill/uBlock/releases/latest \
        | jq -r '.assets[] | select(.name | test("firefox.*\\.xpi$")) | .browser_download_url')
    # The unsigned build if there is one, else whatever Firefox build there is.
    url=$(grep -v signed <<< "$urls" | head -n 1 || true)
    [ -n "$url" ] || url=$(head -n 1 <<< "$urls")
    [ -n "$url" ] || { echo "No uBlock Origin Firefox build in the latest release" >&2; exit 1; }
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    curl -fsSL -o "$tmp/ublock.xpi" "$url"
    rm -rf {{ ublock-dir }} && mkdir -p {{ ublock-dir }}
    unzip -q "$tmp/ublock.xpi" -d {{ ublock-dir }}
    id=$(jq -r '.browser_specific_settings.gecko.id // .applications.gecko.id' {{ ublock-dir }}/manifest.json)
    [ "$id" = "uBlock0@raymondhill.net" ] || { echo "Unexpected uBlock Origin id: $id" >&2; exit 1; }
    echo "uBlock Origin $(jq -r .version {{ ublock-dir }}/manifest.json) from $(basename "$url")"

[private]
ublock-if-missing:
    [ -f {{ ublock-dir }}/manifest.json ] || just ublock

# Builds the APK: `just debug=1 apk` for one you can install, or an unsigned release APK for CI to sign
apk: build-android ublock-if-missing
    cd android && ./gradlew {{ gradle-task }} -PsabiVersion={{ version }}
    @echo "APK: {{ apk-path }}"

# Builds a debug APK and installs it on the connected phone
install:
    just debug=1 apk
    adb install -r android/app/build/outputs/apk/debug/app-debug.apk

# Check for errors and linter warnings
check *args:
    cargo clippy --workspace --all-targets --all-features {{ args }} -- -W clippy::pedantic

# Runs a check with JSON message format for IDE integration
check-json: (check '--message-format=json')

# Run `cargo test`
test *args:
    cargo test --workspace {{ args }}

# Format the Rust code
fmt:
    cargo fmt --all

# Remove Cargo build artifacts
clean:
    cargo clean

# Also remove the Android build, the built core, uBlock Origin and vendored dependencies
clean-dist: clean
    rm -rf .cargo vendor vendor.tar {{ jnilibs }} {{ ublock-dir }}
    rm -rf android/.gradle android/build android/app/build

# Vendor Cargo dependencies locally
vendor:
    #!/usr/bin/env bash
    mkdir -p .cargo
    cargo vendor --locked | head -n -1 > .cargo/config.toml
    echo 'directory = "vendor"' >> .cargo/config.toml
    tar pcf vendor.tar .cargo vendor
    rm -rf .cargo vendor

# Extracts vendored dependencies
[private]
vendor-extract:
    rm -rf vendor
    tar pxf vendor.tar

# Bump the version, commit, and create the v<version> tag that CI releases
tag new-version:
    sed -i '0,/^version = /s/^version = .*/version = "{{ new-version }}"/' Cargo.toml
    cargo check --workspace
    git add Cargo.toml Cargo.lock
    git commit -m "Sabi Resonance {{ new-version }}"
    git tag v{{ new-version }}
    @echo "Push with: git push && git push origin v{{ new-version }}"
