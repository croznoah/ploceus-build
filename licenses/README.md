# Other people's work in this repository

Ploceus is under the MIT license (`../LICENSE`). These parts are not ours and keep their own:

| What | Where | License |
|---|---|---|
| robust (exact geometric predicates), with changes | `vendor/robust` | MIT or Apache-2.0, in that folder |
| Figtree | `ui/assets/fonts`, `crates/ploceus-cli/assets/fonts` | [OFL 1.1](Figtree-OFL.txt) |
| JetBrains Mono | `ui/assets/fonts` | [OFL 1.1](JetBrainsMono-OFL.txt) |
| Noto Sans Math, Noto Sans Symbols 2 (subsets) | `ui/assets/fonts` | [OFL 1.1](../ui/assets/fonts/NotoSans-OFL.txt) |
| Noto Color Emoji | `ui/assets/fonts` | [OFL 1.1](../ui/assets/fonts/NotoColorEmoji-OFL.txt) |
| Lucide icons | `ui/src/lucide.rs` | [ISC](lucide-ISC.txt) |
| Company marks from Simple Icons | `ui/src/brands.rs` | CC0 |
| Company marks from LobeHub Icons | `ui/src/brands.rs` | [MIT](lobe-icons-MIT.txt) |

Company names and marks belong to their owners and only say which model is which. The Rust
crates that a build downloads are listed in `Cargo.lock` and `ui/Cargo.lock`, each under its own
license. The app downloads Chromium (CEF), EasyList and EasyPrivacy, and the agent's Python
packages when it first runs; none of them are in this repository.
