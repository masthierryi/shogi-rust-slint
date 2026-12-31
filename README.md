# Tsume Shogi for traning (AI Slop alert)

<img src="assets/logo.png" alt="Tsume Shogi logo" width="80" height="80">

An AI-generated Rust and Slint Shogi app for Android and desktop. The application code was generated using AI. Fonts, puzzle sources, and build dependencies have their own provenance and licenses.

## Features

- Offline (local-hosted) AI matches, with optional clocks, Fischer and Byoyomi with custom timers
- Tabletop and Alternating mode for local matches with friends
- Tsume shogi (mate puzzle) by length (number of movements) and patterns (15,885 puzzles), Daido (4 puzzles), Endgame (2 puzzles), and one-minute challenge to solve the maximum puzzles you can (by length)
- A simple and visual rules guide
- Ultra customizable boards and pieces
- On-device preferences and progress, with no sign-in, ads or tracking
- The source code is here

### App screenshots

| Home and progress | Puzzle catalog | Wood board |
| --- | --- | --- |
| <img src="assets/screenshots/home.png" alt="Home screen with training options and rank progress" width="260"> | <img src="assets/screenshots/puzzle-catalog.png" alt="Mate puzzle categories and patterns" width="260"> | <img src="assets/screenshots/wood-board.png" alt="Shogi puzzle on a wood board" width="260"> |

| Custom board and pieces | Appearance settings |
| --- | --- |
| <img src="assets/screenshots/custom-board.png" alt="Puzzle with custom background and animal pieces" width="260"> | <img src="assets/screenshots/settings.png" alt="Theme, piece style and board texture settings" width="260"> |

## What was tested

OpenAI Codex (GPT-6.2 Astra) performed the automated checks below. The creator is still learning Shogi, and the app is early in development. The checks make the rules and puzzle answers reproducible for anyone who wants to verify them.

| Check | Method and result |
| --- | --- |
| Game rules | `cargo test -p shogi-core-engine` passed all 11 tests. The suite checks legal move generation, drops and pawn-drop mate, promotion, repetition, notation, and legal AI moves at all nine levels. The opening move counts were exactly 30, 900, and 25,470 at depths 1, 2, and 3. |
| Training puzzles | `python scripts/build_puzzles_db.py` replayed the solutions with the Rust engine and checked every legal defense within each puzzle's mate length. It verified 15,885 exact-length mate puzzles, four Daido puzzles, and two endgame exercises. Each SFEN and USI solution was replayed through `shogi-core-engine` to check legal moves and drops, all defender replies, and exact forced mate in 1, 3, 5, 7, or 9 plies. `classify_puzzles.rs` applied deterministic board-geometry tags. SQLite's `integrity_check` passed. |
| Ranking and classification | Automated tests checked Shogi Gym rating bands from 15-Kyu to 7-Dan, expected-score changes, and hint/retry gain halving. The catalog has 249 active `(move_count, pattern_tag)` groups, including 218 with at least 20 puzzles. |
| AI difficulty | The CLI benchmark measured solve accuracy and time on nine positions and ran 20 paired-opening self-play games. In that run, 9-Dan beat 5-Dan overall and 5-Dan finished behind 1-Dan. The level labels are in-app settings. |
| Build and assets | `cargo check --workspace` passed on Windows. The Android manifest and PNG icon sizes were verified locally. The image picker still needs a test on a physical Android device. |

| Category | Verified puzzles |
| --- | ---: |
| 1-Move (1 ply) | 2,526 |
| 3-Move (3 plies) | 3,471 |
| 5-Move (5 plies) | 3,471 |
| 7-Move (7 plies) | 3,416 |
| 9-Move (9 plies) | 3,001 |
| Daido | 4 |
| Endgame | 2 |
| **Total** | **15,891** |

The game supports structured practice by mate length and pattern, with hints, retries, and accuracy tracking. The automated checks cover rules and answers. Measuring how much players improve requires playtesting.

## License

Original application code is licensed under GPL-3.0-or-later. See [LICENSE](LICENSE). The bundled font subsets retain their [SIL Open Font Licenses](assets/fonts/). The bundled mate catalog adapts [Generated Tsume-Shogi v2 by Shinta Nakayama](https://huggingface.co/datasets/tokoroten-jp/generated-tsume-shogi/tree/v2) under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Positions were sampled, verified again, normalized, and tagged using the English Shogi Gym taxonomy. Additional verified positions came from a second shard of the same Generated Tsume-Shogi v2 dataset, under the same CC BY 4.0 license. The historical Daido Gold street exercise is documented by [Shogi Gym](https://shogi-gym.com/en/tsumeshogi/daido/). Endgame exercises adapt positions from [koba-e964/shogi-mate-problems](https://github.com/koba-e964/shogi-mate-problems/tree/d58d61336dd82096856bc3ac0ba372e5cd722bc8/2022-05-18). The source repository license for those endgame positions has not been confirmed. Exercise provenance is recorded in the [database builder](scripts/build_puzzles_db.py).

## Android distribution

GitHub Releases provides a signed APK for ARM64 and ARMv7. Release tags beginning with `v` publish the verified GitHub APK. The unsigned F-Droid build is available as a workflow artifact when its build passes. The GitHub APK uses the repository signing secrets `KEYSTORE_BASE64`, `KEYSTORE_PASSWORD`, `KEY_ALIAS`, and `KEY_PASSWORD`. Keep the keystore backed up to preserve update compatibility. Android requires the same signing certificate for an in-place update. Older preview builds may use a different certificate and require a fresh installation. F-Droid uses its own signing key. Device developer-verification policies can also apply, including in Brazil.

### F-Droid source build

The package ID is `io.github.thierry.shogirust`. Use JDK 17, Gradle 8.10.2, Android SDK 35 and Android NDKs r26d and r28c. Add the Rust targets `aarch64-linux-android` and `armv7-linux-androideabi`. Install Python 3.11, Clang/libclang 17, GN and Ninja, and configure `LIBCLANG_PATH` and `CLANG_PATH` for LLVM 17.

```sh
gradle -p android :app:assembleRelease -Pfdroid
```

This builds Skia from source and leaves the APK unsigned for F-Droid's signer. The output is `android/app/build/outputs/apk/release/app-release-unsigned.apk`. Listing descriptions and changelogs are in [Fastlane metadata](fastlane/metadata/android/en-US/).

Before requesting inclusion, confirm redistribution rights for the third-party puzzle entries identified in the database builder. The GPL grant for the application code does not establish rights over these external puzzle sources. F-Droid also reviews published maintenance history and builds the app independently. See the [inclusion policy](https://f-droid.org/docs/Inclusion_Policy/) and [submission guide](https://f-droid.org/docs/Submitting_to_F-Droid_Quick_Start_Guide/).

## Run locally on Windows

Open PowerShell in the repository and run:

```powershell
cargo run -p shogi-app
cargo test -p shogi-core-engine
cargo check --workspace
cargo run --release -p shogi-core-engine --example bench_ai
```

The first command opens the desktop app. Close its window before running the remaining commands in the same terminal.
