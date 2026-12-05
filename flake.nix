{
  description = "Sabi Resonance: a web music player for Android on GeckoView, with a Rust core";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    crane.url = "github:ipetkov/crane";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      flake-utils,
      crane,
      rust-overlay,
    }:
    # The Android NDK only ships x86_64 Linux binaries.
    flake-utils.lib.eachSystem [ "x86_64-linux" ] (
      system:
      let
        pkgs = import nixpkgs {
          inherit system;
          overlays = [ rust-overlay.overlays.default ];
          config = {
            # The Android NDK and platform tools are unfree.
            allowUnfree = true;
            android_sdk.accept_license = true;
          };
        };
        inherit (pkgs) lib;

        # The same Rust as CI: rust-toolchain.toml, including the
        # aarch64-linux-android target.
        toolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
        craneLib = (crane.mkLib pkgs).overrideToolchain (_: toolchain);

        # The Rust workspace, plus the bridge's page scripts: a test checks
        # that the core's script list matches the files.
        src = lib.fileset.toSource {
          root = ./.;
          fileset = lib.fileset.unions [
            ./Cargo.toml
            ./Cargo.lock
            ./rust-toolchain.toml
            ./sabi-resonance
            ./sabi-resonance-jni
            ./android/app/src/main/assets/extensions/bridge/scripts
          ];
        };

        commonArgs = {
          inherit src;
          inherit (craneLib.crateNameFromCargoToml { cargoToml = ./Cargo.toml; }) version;
          pname = "sabi-resonance";
          strictDeps = true;
        };
        cargoArtifacts = craneLib.buildDepsOnly commonArgs;

        # Only the NDK (for libsabi_core.so) and adb: the APK itself needs
        # GeckoView's Android platform, which Gradle installs into a writable
        # SDK (Android Studio's, or CI's).
        ndkVersion = "27.2.12479018";
        android = pkgs.androidenv.composeAndroidPackages {
          platformVersions = [ ];
          buildToolsVersions = [ ];
          includeCmake = false;
          includeEmulator = false;
          includeNDK = true;
          ndkVersions = [ ndkVersion ];
        };
        ndk = "${android.androidsdk}/libexec/android-sdk/ndk-bundle";
      in
      {
        checks = {
          sabi-resonance-test = craneLib.cargoTest (commonArgs // { inherit cargoArtifacts; });

          sabi-resonance-clippy = craneLib.cargoClippy (
            commonArgs
            // {
              inherit cargoArtifacts;
              cargoClippyExtraArgs = "--workspace --all-targets --all-features -- -W clippy::pedantic --deny warnings";
            }
          );

          sabi-resonance-fmt = craneLib.cargoFmt { inherit (commonArgs) src pname version; };
        };

        devShells.default = craneLib.devShell {
          checks = self.checks.${system};

          packages = with pkgs; [
            android.platform-tools # adb, for `just install`
            cargo-ndk
            curl
            jdk17
            jq
            just
            unzip
          ];

          ANDROID_NDK_HOME = ndk;
          ANDROID_NDK_ROOT = ndk;
          JAVA_HOME = pkgs.jdk17.home;
        };

        formatter = pkgs.nixfmt-rfc-style;
      }
    );
}
