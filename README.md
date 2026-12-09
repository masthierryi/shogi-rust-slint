# AI SLOP Shogi

An AI-generated Rust and Slint Shogi app for Android and desktop. The application code was generated using AI. Fonts, puzzle sources, and build dependencies have their own provenance and licenses.

## Features

- Offline local and AI matches, with optional clocks
- Mate puzzles by length, rank, and pattern, plus a one-minute challenge
- A rules guide and customizable boards and pieces
- On-device preferences and progress, with no sign-in or tracking

## License

Original application code is licensed under GPL-3.0-or-later. See [LICENSE](LICENSE). The bundled font subsets retain their [SIL Open Font Licenses](assets/fonts/). Third-party puzzle provenance is recorded in the [database builder](scripts/build_puzzles_db.py).

## Android distribution

GitHub Releases provides the signed preview APK for ARM64 and ARMv7. Install it as a fresh app if no compatible installation exists. Android requires the same signing certificate for an in-place update. GitHub runner debug certificates can differ between builds, and the F-Droid distribution uses a separate signing key. Device developer-verification policies can also apply, including in Brazil.

### F-Droid source build

The package ID is `io.github.thierry.shogirust`. Use JDK 17, Gradle 8.10.2, Android SDK 35 and Android NDKs r26d and r28c. Add the Rust targets `aarch64-linux-android` and `armv7-linux-androideabi`. Install Python 3.11, Clang/libclang 17, GN and Ninja, and configure `LIBCLANG_PATH` and `CLANG_PATH` for LLVM 17.

```sh
gradle -p android :app:assembleRelease -Pfdroid
```

This builds Skia from source and leaves the APK unsigned for F-Droid's signer. The output is `android/app/build/outputs/apk/release/app-release-unsigned.apk`. Listing descriptions and changelogs are in [Fastlane metadata](fastlane/metadata/android/en-US/).

Before requesting inclusion, confirm redistribution rights for the third-party puzzle entries identified in the database builder. The GPL grant for the application code does not establish rights over these external puzzle sources. F-Droid also reviews published maintenance history and builds the app independently. See the [inclusion policy](https://f-droid.org/docs/Inclusion_Policy/) and [submission guide](https://f-droid.org/docs/Submitting_to_F-Droid_Quick_Start_Guide/).
