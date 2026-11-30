//! What the overlays show right now, shared by the reading (engine.rs), the pages that draw the
//! overlays elsewhere (the TV page, tv_server.rs; on the desktop also the OBS page and the window's
//! overlays) and the list of recent lines for the phone page.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Menu text translations, for one target language (the translator's answers in another are dropped).
#[derive(Default)]
pub struct MenuCache {
    pub lang: String,
    pub map: HashMap<String, String>,
}

#[derive(Default)]
pub struct Live {
    /// A game page (a menu, a "mission failed" page …) is on screen; the full-window overlay shows it.
    pub screen_active: AtomicBool,
    /// The profile screen currently shown (layout JSON) and its translated reason line, for windows
    /// that open after the screen appeared.
    pub screen: Mutex<Option<serde_json::Value>>,
    /// Where the game page on screen has text marked private (other players' names): x, y, w, h
    /// fractions. Snapshots leave it out.
    pub screen_private: Mutex<Vec<[f64; 4]>>,
    pub screen_reason: Mutex<serde_json::Value>,
    /// Area id -> {"en": ..., "ar": ...} currently shown by that area's overlay (for saved frames).
    pub on_screen: Mutex<HashMap<String, serde_json::Value>>,
    /// Area id -> the full translation event now shown (segments, size, place), for the OBS and TV pages.
    pub shown: Mutex<HashMap<String, serde_json::Value>>,
    /// Area id -> the game's text seen there and not translated on screen yet: {"seq", "text_box",
    /// "game_box", "line_h"} (seq 0 = not sent to the translator yet). With the "over the game's
    /// text" look its black box goes up at once (Read Areas: "black box as soon as the text appears").
    pub covers: Mutex<HashMap<String, serde_json::Value>>,
    /// GTA VI's phone held up: where its screen is and its pieces' translations ({"screen", "pieces"};
    /// see engine::read_phone), for the overlay that draws them beside it.
    pub phone: Mutex<Option<serde_json::Value>>,
    /// When the phone was last seen (it goes a moment after it's put away).
    pub phone_seen: Mutex<Option<std::time::Instant>>,
    /// The phone's pieces as read before (see phone::steady).
    pub phone_pieces: Mutex<Vec<crate::phone::Seen>>,
    /// The phone's translations are up (its overlay window shows).
    pub phone_active: AtomicBool,
    /// GTA VI's message bubble at the bottom right as last read (see chat.rs): the picture of its box
    /// then (read again only when it changes), the box, and what was read.
    pub chat_read: Mutex<Option<(Vec<u8>, (u32, u32, u32, u32), Option<crate::chat::Bubble>)>>,
    /// Pause-menu text translated by the translator this session: English -> translation, in one language.
    pub menu_cache: Mutex<MenuCache>,
    /// …and the menu text it couldn't translate (asked again later).
    pub menu_failed: Mutex<Vec<String>>,
    /// Recent translations for the home-network page, newest last, and their ids.
    pub live_log: Mutex<VecDeque<serde_json::Value>>,
    pub live_seq: AtomicU64,
    /// the target language for that page: {"code": "ar", "rtl": true}
    pub live_lang: Mutex<serde_json::Value>,
    /// the home-network server is running
    pub lan_running: AtomicBool,
    /// why the home-network server couldn't start listening
    pub lan_error: Mutex<Option<String>>,
    /// TVs connected to show the overlays (the VI Translator app on the TV), with their keys
    pub tvs: crate::tv::Tvs,
    /// the "Live translations" switch is off: the home-network page gets no lines meanwhile
    pub live_off: AtomicBool,
    /// Area id -> the lines shown there before the one up now, for the TV's older lines
    /// (Config::tv_lines). See `line_shown` and `line_hidden`.
    pub older: Mutex<HashMap<String, Older>>,
}

/// The lines an area showed lately, oldest first, and since when it has been blank.
#[derive(Default)]
pub struct Older {
    lines: VecDeque<serde_json::Value>,
    blank_since: Option<Instant>,
}

/// Older lines kept per area (the TV shows up to this many above the newest).
pub const OLDER_KEEP: usize = 3;
/// An area blank this long starts a new conversation: the lines before go.
pub const OLDER_GAP: Duration = Duration::from_secs(8);

/// Areas whose older lines the TV shows: the spoken lines (subtitles, and the player's own areas),
/// not GTA VI's help box or its instructions, which say one thing at a time.
pub fn keeps_older(area: &str) -> bool {
    !matches!(area, "help" | "instructions")
}

/// `area` shows `now` in place of `was` (what it showed until now, if anything).
pub fn line_shown(live: &Live, area: &str, was: Option<serde_json::Value>, now: &serde_json::Value) {
    line_shown_at(live, area, was, now, Instant::now());
}

fn line_shown_at(live: &Live, area: &str, was: Option<serde_json::Value>, now: &serde_json::Value, at: Instant) {
    let mut all = live.older.lock().unwrap();
    let o = all.entry(area.to_string()).or_default();
    // (blank a while: another conversation)
    if o.blank_since.take().is_some_and(|t| at.saturating_duration_since(t) >= OLDER_GAP) {
        o.lines.clear();
    }
    // (the same line sent again, with the game's colours: not an older one)
    if let Some(w) = was.filter(|w| w["at"] != now["at"]) {
        keep_older(o, w);
    }
}

/// `area` went blank; it showed `was` until now.
pub fn line_hidden(live: &Live, area: &str, was: Option<serde_json::Value>) {
    line_hidden_at(live, area, was, Instant::now());
}

fn line_hidden_at(live: &Live, area: &str, was: Option<serde_json::Value>, at: Instant) {
    let mut all = live.older.lock().unwrap();
    let o = all.entry(area.to_string()).or_default();
    if let Some(w) = was {
        keep_older(o, w);
    }
    o.blank_since.get_or_insert(at);
}

/// Keep a line that was shown (only what the TV draws it with), unless it says nothing or the same
/// as the one kept before it.
fn keep_older(o: &mut Older, ev: serde_json::Value) {
    let plain = |v: &serde_json::Value| -> String {
        v["segments"].as_array().map(|s| s.iter().filter_map(|p| p[0].as_str()).collect::<String>()).unwrap_or_default().trim().to_string()
    };
    let text = plain(&ev);
    if text.is_empty() || o.lines.back().is_some_and(|l| plain(l) == text) {
        return;
    }
    o.lines.push_back(serde_json::json!({ "segments": ev["segments"], "line_h": ev["line_h"] }));
    while o.lines.len() > OLDER_KEEP {
        o.lines.pop_front();
    }
}

/// The older lines for each area showing a line now: the last `n`, oldest first.
fn older_view(live: &Live, shown: &HashMap<String, serde_json::Value>, n: usize) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    if n == 0 {
        return out.into();
    }
    let all = live.older.lock().unwrap();
    for (area, o) in all.iter() {
        if !keeps_older(area) || o.lines.is_empty() || !shown.contains_key(area) {
            continue;
        }
        let skip = o.lines.len().saturating_sub(n);
        out.insert(area.clone(), o.lines.iter().skip(skip).cloned().collect::<Vec<_>>().into());
    }
    out.into()
}

/// How many recent lines the page can fetch.
pub const KEEP: usize = 200;

/// Remember a line that was just shown, for the page.
/// `en_segments` and `segments`: the English and the translation with the game's button icons
/// (data URLs), for the page to draw them; `en` and "text" have 🎮 in their place.
pub fn push(live: &Live, area: &str, en: &str, en_segments: &[(String, Option<String>)], segments: &[(String, Option<String>)], at_ms: u64) {
    // "Live translations" switched off: the list pauses (and switching it back on doesn't dump what came
    // in meanwhile). Independent of the overlays: with this on, the list keeps filling with them off.
    if live.live_off.load(Ordering::Relaxed) {
        return;
    }
    let text: String = segments
        .iter()
        .map(|(t, c)| if c.as_deref().is_some_and(|c| c.starts_with("icon:")) { "🎮" } else { t.as_str() })
        .collect();
    if text.trim().is_empty() {
        return;
    }
    let id = live.live_seq.fetch_add(1, Ordering::Relaxed) + 1;
    let mut log = live.live_log.lock().unwrap();
    // the same line sent again with the game's colours (same area and start): the first goes
    log.retain(|l| !(l["area"] == area && l["at"] == at_ms));
    log.push_back(serde_json::json!({ "id": id, "at": at_ms, "area": area, "en": en, "text": text.trim(), "en_segs": en_segments, "segs": segments }));
    while log.len() > KEEP {
        log.pop_front();
    }
}

/// What a page needs to draw the overlays over the whole game picture (the TV page, and the
/// desktop's OBS page): where the areas are, their style, and what each shows now. Never settings
/// beyond that (keys, passwords) or the picture; private screen text is never in `screen` (it's
/// taken out before a page is shown).
pub fn overlay_state(cfg: &Mutex<crate::config::Config>, live: &Live) -> serde_json::Value {
    let (areas, style, profile_opts, overlays, lang, tv_lines) = {
        let c = cfg.lock().unwrap();
        (c.areas.clone(), c.style.clone(), c.profile_opts.clone(), c.overlays_enabled, c.target_lang.clone(), c.tv_lines)
    };
    // (each area's effects as they apply: the player's own, else the game's default)
    let area_fx = cfg.lock().unwrap().fx_all();
    let shown = live.shown.lock().unwrap().clone();
    let older = older_view(live, &shown, (tv_lines.clamp(1, OLDER_KEEP as u32 + 1) - 1) as usize);
    serde_json::json!({
        "build": crate::net::build_id(),
        "areas": areas,
        "style": style,
        "profile_opts": profile_opts,
        // the header's Overlays switch: off = draw nothing
        "overlays": overlays,
        "lang": lang,
        "shown": shown,
        // (the TV page: the lines before the newest, drawn above it; Config::tv_lines)
        "older": older,
        "covers": live.covers.lock().unwrap().clone(),
        "phone": live.phone.lock().unwrap().clone(),
        "area_fx": area_fx,
        "screen": live.screen.lock().unwrap().clone(),
        "reason": live.screen_reason.lock().unwrap().clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn keeps_the_last_lines_with_icons_as_a_game_pad() {
        let live = Live::default();
        for i in 0..(KEEP + 5) {
            push(&live, "subtitles", &format!("Line {i}"), &[], &[(format!("سطر {i}"), None)], 1000 + i as u64);
        }
        let en_icon = [("Press ".into(), None), (String::new(), Some("icon:data:x".into()))];
        push(&live, "help", "Press 🎮", &en_icon, &[("اضغط ".into(), None), (String::new(), Some("icon:data:x".into()))], 9);
        push(&live, "help", "nothing", &[], &[(" ".into(), None)], 10); // blank: not kept
        let log = live.live_log.lock().unwrap();
        assert_eq!(log.len(), KEEP);
        assert_eq!(log.back().unwrap()["text"], "اضغط 🎮");
        // the icons themselves too, for the page to draw them in both lines
        assert_eq!(log.back().unwrap()["segs"][1][1], "icon:data:x");
        assert_eq!(log.back().unwrap()["en_segs"][1][1], "icon:data:x");
        let ids: Vec<u64> = log.iter().map(|l| l["id"].as_u64().unwrap()).collect();
        assert!(ids.windows(2).all(|w| w[0] < w[1]), "ids increase");
        assert_eq!(log.front().unwrap()["en"], "Line 6");
    }

    #[test]
    fn the_tv_state_has_the_overlays_only() {
        let c = Mutex::new(Config { deepl_key: "secret-deepl-key".into(), claude_key: "secret-claude-key".into(), openai_key: "secret-openai-key".into(), ..Config::default() });
        let live = Live::default();
        let v = overlay_state(&c, &live);
        let text = v.to_string();
        assert!(!text.contains("secret-"), "{text}");
        for key in ["areas", "style", "shown", "screen", "overlays", "lang"] {
            assert!(v.get(key).is_some(), "{key}");
        }
        assert!(v.get("status").is_none() && v.get("frame").is_none() && v.get("preview").is_none());
    }

    fn line(text: &str, at: u64) -> serde_json::Value {
        serde_json::json!({ "area": "subtitles", "segments": [[text, null]], "line_h": 0.03, "at": at })
    }

    /// Show `text` in `area` at `t` (what the presenter does), the way engine.rs does it.
    fn show(live: &Live, area: &str, text: &str, at: u64, t: Instant) {
        let now = line(text, at);
        let was = live.shown.lock().unwrap().insert(area.into(), now.clone());
        line_shown_at(live, area, was, &now, t);
    }

    fn hide(live: &Live, area: &str, t: Instant) {
        let was = live.shown.lock().unwrap().remove(area);
        line_hidden_at(live, area, was, t);
    }

    fn older_texts(c: &Mutex<Config>, live: &Live, area: &str) -> Vec<String> {
        let v = overlay_state(c, live);
        v["older"][area].as_array().map(|l| l.iter().map(|x| x["segments"][0][0].as_str().unwrap().to_string()).collect()).unwrap_or_default()
    }

    #[test]
    fn the_tv_gets_the_lines_before_the_newest() {
        let c = Mutex::new(Config { tv_lines: 3, ..Config::default() });
        let live = Live::default();
        let t = Instant::now();
        show(&live, "subtitles", "one", 1, t);
        assert!(older_texts(&c, &live, "subtitles").is_empty());
        show(&live, "subtitles", "two", 2, t);
        show(&live, "subtitles", "two", 2, t); // (the same line again, with the game's colours)
        // a short blank between two lines: still the same conversation
        hide(&live, "subtitles", t);
        assert!(overlay_state(&c, &live)["older"].get("subtitles").is_none(), "nothing above a blank area");
        show(&live, "subtitles", "three", 3, t + Duration::from_secs(2));
        show(&live, "subtitles", "four", 4, t + Duration::from_secs(3));
        assert_eq!(older_texts(&c, &live, "subtitles"), ["two", "three"]);
        // one line: the newest alone
        c.lock().unwrap().tv_lines = 1;
        assert!(overlay_state(&c, &live)["older"].as_object().unwrap().is_empty());
        // more than the app keeps: as many as it keeps
        c.lock().unwrap().tv_lines = 99;
        assert_eq!(older_texts(&c, &live, "subtitles"), ["one", "two", "three"]);
    }

    #[test]
    fn a_long_blank_starts_a_new_conversation() {
        let c = Mutex::new(Config { tv_lines: 2, ..Config::default() });
        let live = Live::default();
        let t = Instant::now();
        show(&live, "subtitles", "one", 1, t);
        hide(&live, "subtitles", t + Duration::from_secs(1));
        // (hidden again later: the blank started at the first)
        hide(&live, "subtitles", t + Duration::from_secs(5));
        show(&live, "subtitles", "two", 2, t + Duration::from_secs(1) + OLDER_GAP);
        assert!(older_texts(&c, &live, "subtitles").is_empty());
    }

    #[test]
    fn the_help_box_shows_its_newest_line_alone() {
        let c = Mutex::new(Config { tv_lines: 3, ..Config::default() });
        let live = Live::default();
        let t = Instant::now();
        show(&live, "help", "one", 1, t);
        show(&live, "help", "two", 2, t);
        show(&live, "area_x", "one", 1, t);
        show(&live, "area_x", "two", 2, t);
        let v = overlay_state(&c, &live);
        assert!(v["older"].get("help").is_none());
        assert_eq!(older_texts(&c, &live, "area_x"), ["one"]);
    }
}
