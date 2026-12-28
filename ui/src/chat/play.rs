//! The scene `editor-chat-play`: the chat as a file says (`PLOCEUS_CHAT`), for screenshots of any
//! state it can be in. No agent runs. The file holds `saved` (chats, as they are kept) and
//! `current` (the one shown); `ask`, a message that is sent, `ago` seconds since, and the agent's
//! `events` in answer; then `steer` (messages sent meanwhile), `text` (what is in the
//! box), `open` (lines that are open), and how it ends: `end` or `stop`. `list`: the list of chats.

use super::*;

pub(super) fn scene(st: &mut ChatState, design: u32, now: f64) {
    let read = |p: std::ffi::OsString| serde_json::from_slice::<serde_json::Value>(&std::fs::read(p).ok()?).ok();
    let Some(v) = std::env::var_os("PLOCEUS_CHAT").and_then(read) else { return };
    let words = |k: &str| v[k].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect::<Vec<_>>();
    if v["saved"].is_object() {
        st.load(design, &v["saved"], Vec::new);
    }
    st.design(design).current = v["current"].as_u64();
    st.open.extend(words("open"));
    if let Some(ask) = v["ask"].as_str() {
        st.send(design, ask.into(), now, None);
        let Some(r) = &mut st.run else { return };
        (r.live, r.started) = (true, now - v["ago"].as_f64().unwrap_or(0.0));
        let key = (design, r.thread);
        st.live.insert(key, Default::default());
        for e in v["events"].as_array().into_iter().flatten() {
            st.apply(key, e.clone(), now);
        }
        if let Some(Item::Thinking { streaming: true, started, .. }) = st.thread_mut(key).and_then(|t| t.items.last_mut()) {
            *started = now - 6.0;
        }
        for text in words("steer") {
            let id = st.id();
            if let Some(th) = st.thread_mut(key) {
                th.items.push(Item::User { id, text, attachments: vec![].into(), steer: Some("pending") });
            }
        }
        if v["end"].as_bool() == Some(true) {
            st.end_run(key, now, None);
        } else if v["stop"].as_bool() == Some(true) {
            st.stop(now);
        }
        // (Ploceus works on in the chat that was asked, while another is open.)
        if v["elsewhere"].is_u64() {
            st.design(design).current = v["elsewhere"].as_u64();
        }
    }
    st.text = v["text"].as_str().unwrap_or("").into();
    st.scene_top = v["top"].as_bool() == Some(true);
    st.list = v["list"].as_bool() == Some(true);
}
