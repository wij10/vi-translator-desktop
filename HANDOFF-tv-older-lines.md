# Handoff: older lines on the TV (branch `tv-older-lines`)

## Goal
Make a connected TV show, above the newest subtitle line, the 1–3 lines just before it,
smaller and lighter, like the owner's own "ps-sub" project does (its `lines` setting, older rows
at 0.75 scale). Default stays 1 line (unchanged behaviour). User wants 2.

## Repo / git
- Fork: `origin` = git@github.com:wij10/vi-translator-desktop.git
- Upstream: `upstream` = https://github.com/vi-translator/vi-translator-desktop.git
- `main` was fast-forwarded to upstream v1.4.4 (b46e280) and pushed to origin.
- Branch `tv-older-lines` is cut from b46e280; the work below is committed there and pushed to `origin`.
- Commit/push further changes only when the user asks.

## How the TV path works (background)
- The PC serves the TV page at `/tv?t=<key>`; the page long-polls `/tv.json`, which is
  `overlay_state` in `core/src/live.rs` (version = hash of the JSON, re-checked every 20 ms, up to 1 s).
- The presenter loop in `core/src/engine.rs` (Act::Show / Act::Hide, around line 567) writes the
  line currently shown per area into `live.shown`.
- TV side (separate repo vi-translator/vi-translator-webos-tv) is a webOS app that plays HDMI and
  shows the PC's `/tv` page in an iframe. No change was needed there.

## What was changed (9 files)
- `core/src/config.rs`: new `pub tv_lines: u32` (default 1). Clamped where used (1..=OLDER_KEEP+1).
- `core/src/live.rs`:
  - `Live.older: Mutex<HashMap<String, Older>>`; `Older { lines: VecDeque<Value>, blank_since: Option<Instant> }`.
  - `OLDER_KEEP = 3`, `OLDER_GAP = 8 s` (a blank this long starts a new conversation → history cleared).
  - `keeps_older(area)` — false for `help` / `instructions` boxes.
  - `line_shown(live, area, was, now)` / `line_hidden(live, area, was)` — called by the presenter;
    the previous line is kept when a new one replaces it (`"at"` differs) or when it is hidden.
    Stored as `{segments, line_h}`; empty or same-as-last text is skipped.
  - `older_view(...)` → `overlay_state` now includes `"older": { <area id>: [oldest..newest-1] }`,
    only for areas currently showing a line.
  - 3 unit tests (`the_tv_gets_the_lines_before_the_newest`, `a_long_blank_starts_a_new_conversation`,
    `the_help_box_shows_its_newest_line_alone`).
- `core/src/engine.rs`: Show/Hide now call `line_shown` / `line_hidden`; language change clears `live.older`.
- `ui/common.js`: `drawOlder(box, a, baseStyle, opts, ev, lines, k, sizeH, maxW)` (exported) —
  absolutely positioned column above the box (`bottom: 100%`), each row rendered with `renderBox`
  at `OLDER_SCALE = 0.75`, opacity 0.85, background opacity capped at 0.5.
- `ui/tv.html`: after `AS.drawLine(...)` calls `AS.drawOlder(...)` when `state.older[a.id]` exists.
- `ui/index.html` + `ui/app.js` + `ui/style.css`: "Lines on the TV" `<select id="tv_lines">` (1–4)
  under the TV section of the "Show on" tab; saved to `cfg.tv_lines`.
- `ui/i18n/th.js`: Thai strings for the label and hint (other languages fall back to English).
- Note: the Tauri CLI build rewrites `src-tauri/Cargo.toml` (`tauri-build = { version = "2", features = [] }`);
  that is not part of this work — revert it with `git checkout -- src-tauri/Cargo.toml` after building.

## Verified
- `cargo test` in `core`: 136 passed, 2 ignored. `core/ffi` compiles. `node --check` on the JS.
- TV page previewed in a browser against a mock `/tv.json` at 1280×720 (box look and no-box look):
  older lines stack correctly above the newest.
- Built and installed on this Mac:
  ```
  PATH=/opt/homebrew/bin:$PATH CMAKE_POLICY_VERSION_MINIMUM=3.5 \
    npx @tauri-apps/cli@2.12.5 build --target aarch64-apple-darwin --bundles app
  ```
  (needs `brew install cmake` for sdl2-sys; cmake 4 needs the policy env var).
  Output copied to `~/Applications/VI Translator (TV lines).app`, ad-hoc signed. The official
  `/Applications/VI Translator.app` is untouched. Both share settings in
  `~/Library/Application Support/com.vitranslator.app` — don't run both at once (port clash), and
  don't press "Update now" in the custom build (it would install the official one over it).

## Not verified / next steps
1. The new setting in the real desktop window, and the feature on a real LG TV.
2. Tune look after the real-TV test if needed (scale, opacity, gap above the box, OLDER_GAP).
3. Optional: translate the two new UI strings into the other i18n files.
4. Maybe open a PR to upstream, if the user wants (delete this handoff file from the branch first).
