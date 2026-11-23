// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Which of a message's parts its HTML shows in place, decided in one way for every use of it
//! (AU3-15): the attachment list and its filters ([`crate::Message::listed_attachments`]), the
//! pictures a reply carries with its quote, the parts brought in with a body for a reply, and a
//! `.pst` file's inline pictures.
//!
//! A part is shown in place only when an `<img>` of the HTML asks for it by its `Content-ID`
//! (`src="cid:…"`, [`shown_ids`]) and it is a picture the reading pane draws, a PNG, JPEG, GIF or
//! WebP by its own bytes ([`is_picture`]). A `cid:` written anywhere else (in text, a comment, a
//! link) shows nothing, and a file of any other kind is listed whatever the HTML says of it.
//!
//! The HTML is the sender's: it is read once, to its end, with caps on the tags looked at and
//! the ids kept.

use std::borrow::Cow;

use crate::{Attachment, Message};

/// Most content ids kept from one body.
pub const MAX_SHOWN_IDS: usize = 4_096;
/// Most tags looked at in one body.
const MAX_TAGS: usize = 500_000;
/// Longest content id read.
const MAX_ID_BYTES: usize = 998;

/// The content ids the `<img>` elements of an HTML body ask for, each as written (without `cid:`
/// and any angle brackets) and with `%xx` decoded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShownIds(Vec<String>);

impl ShownIds {
    /// Whether `content_id` is one of them: as written, then without regard to letter case (as
    /// the reading pane finds the part a `cid:` address names).
    pub fn shows(&self, content_id: &str) -> bool {
        !content_id.is_empty() && self.0.iter().any(|id| id == content_id || id.eq_ignore_ascii_case(content_id))
    }

    /// Whether any `<img>` asks for a part by `cid:`.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Whether `data` is a picture the reading pane draws, by its own bytes: a PNG, JPEG, GIF or WebP.
pub fn is_picture(data: &[u8]) -> bool {
    data.starts_with(b"\x89PNG\r\n\x1a\n")
        || data.starts_with(&[0xFF, 0xD8, 0xFF])
        || data.starts_with(b"GIF87a")
        || data.starts_with(b"GIF89a")
        || (data.get(..4) == Some(b"RIFF".as_slice()) && data.get(8..12) == Some(b"WEBP".as_slice()))
}

/// Whether `a` is a picture: by its bytes when they are in memory, else by its declared type
/// (one kept outside memory was read whole when it came, and is told by what it was said to be).
pub fn is_picture_part(a: &Attachment) -> bool {
    if a.is_loaded() {
        return is_picture(&a.data);
    }
    let mime = a.mime.trim().to_ascii_lowercase();
    matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/jpg" | "image/pjpeg" | "image/gif" | "image/webp")
}

/// Whether the HTML whose ids are `ids` shows `a` in place: an `<img>` asks for its `Content-ID`
/// and it is a picture ([`is_picture_part`]).
pub fn shown_in_place(ids: &ShownIds, a: &Attachment) -> bool {
    !a.content_id.is_empty() && ids.shows(&a.content_id) && is_picture_part(a)
}

/// The content ids the `<img>` elements of `html` ask for (`src="cid:…"`), at most
/// [`MAX_SHOWN_IDS`]. Comments are passed over; only the first `src` of an element counts.
pub fn shown_ids(html: &str) -> ShownIds {
    let mut out = Vec::new();
    let bytes = html.as_bytes();
    let mut at = 0usize;
    let mut tags = 0usize;
    while let Some(found) = bytes.get(at..).and_then(|rest| rest.iter().position(|b| *b == b'<')) {
        let start = at.saturating_add(found);
        tags = tags.saturating_add(1);
        if tags > MAX_TAGS || out.len() >= MAX_SHOWN_IDS {
            break;
        }
        let rest = bytes.get(start..).unwrap_or_default();
        if rest.starts_with(b"<!--") {
            match rest.get(4..).and_then(|r| r.windows(3).position(|w| w == b"-->")) {
                Some(end) => at = start.saturating_add(4).saturating_add(end).saturating_add(3),
                None => break,
            }
            continue;
        }
        let name_len = rest.get(1..).unwrap_or_default().iter().take_while(|b| b.is_ascii_alphanumeric()).count();
        let name = rest.get(1..1usize.saturating_add(name_len)).unwrap_or_default();
        if !name.eq_ignore_ascii_case(b"img") {
            at = start.saturating_add(1);
            continue;
        }
        let (src, end) = first_src(rest.get(1usize.saturating_add(name_len)..).unwrap_or_default());
        at = start.saturating_add(1).saturating_add(name_len).saturating_add(end);
        let Some(id) = src.and_then(content_id) else { continue };
        let decoded = percent_decode(&id);
        if decoded != id && out.len() < MAX_SHOWN_IDS {
            out.push(decoded);
        }
        if out.len() < MAX_SHOWN_IDS {
            out.push(id);
        }
    }
    ShownIds(out)
}

/// The value of the first `src` attribute in the attributes `rest` of a tag, and how far the tag
/// went (past its `>`, or to the end).
fn first_src(rest: &[u8]) -> (Option<&[u8]>, usize) {
    let mut i = 0usize;
    let mut src = None;
    loop {
        while rest.get(i).is_some_and(|b| b.is_ascii_whitespace() || *b == b'/') {
            i += 1;
        }
        match rest.get(i) {
            None => return (src, i),
            Some(b'>') => return (src, i + 1),
            Some(_) => {}
        }
        let name_start = i;
        while rest.get(i).is_some_and(|b| !b.is_ascii_whitespace() && !matches!(b, b'=' | b'>' | b'/')) {
            i += 1;
        }
        let name = rest.get(name_start..i).unwrap_or_default();
        while rest.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        let mut value: &[u8] = &[];
        if rest.get(i) == Some(&b'=') {
            i += 1;
            while rest.get(i).is_some_and(u8::is_ascii_whitespace) {
                i += 1;
            }
            match rest.get(i) {
                Some(&quote @ (b'"' | b'\'')) => {
                    let begin = i + 1;
                    let len = rest.get(begin..).unwrap_or_default().iter().position(|b| *b == quote);
                    let end = len.map_or(rest.len(), |len| begin + len);
                    value = rest.get(begin..end).unwrap_or_default();
                    i = end.saturating_add(1).min(rest.len());
                }
                _ => {
                    let begin = i;
                    while rest.get(i).is_some_and(|b| !b.is_ascii_whitespace() && *b != b'>') {
                        i += 1;
                    }
                    value = rest.get(begin..i).unwrap_or_default();
                }
            }
        } else if name.is_empty() {
            // Nothing that makes a name: step over it.
            i += 1;
        }
        if src.is_none() && name.eq_ignore_ascii_case(b"src") {
            src = Some(value);
        }
    }
}

/// The content id a `src` value names, when it is a `cid:` address.
fn content_id(src: &[u8]) -> Option<String> {
    let src = src.trim_ascii();
    let scheme = src.get(..4)?;
    if !scheme.eq_ignore_ascii_case(b"cid:") {
        return None;
    }
    let id = src.get(4..)?.trim_ascii();
    let id = id.strip_prefix(b"<").unwrap_or(id);
    let id = id.strip_suffix(b">").unwrap_or(id);
    if id.is_empty() || id.len() > MAX_ID_BYTES {
        return None;
    }
    std::str::from_utf8(id).ok().map(str::to_string)
}

/// Whether this build's window can download pictures on the web when the owner asks: a desktop
/// or phone one can, the browser's can't. What the pane shows of a message made of nothing but
/// such pictures turns on it ([`mailcraft_html::shows_html`]).
pub const CAN_DOWNLOAD: bool = cfg!(not(target_arch = "wasm32"));

/// The part of `m` a picture's `cid:` address refers to: compared with each part's `Content-ID`
/// as written, then with `%xx` decoded, then without regard to letter case. The reading pane's
/// lookup, and so the one that decides whether it shows a picture.
pub fn part<'a>(m: &'a Message, src: &str) -> Option<&'a Attachment> {
    let src = src.trim();
    let id = src.get(..4).filter(|scheme| scheme.eq_ignore_ascii_case("cid:")).and_then(|_| src.get(4..))?;
    let id = id.trim().trim_start_matches('<').trim_end_matches('>');
    if id.is_empty() {
        return None;
    }
    let decoded = percent_decode(id);
    let parts = || m.attachments.iter().filter(|a| !a.content_id.is_empty());
    parts()
        .find(|a| a.content_id == id)
        .or_else(|| parts().find(|a| a.content_id == decoded))
        .or_else(|| parts().find(|a| a.content_id.eq_ignore_ascii_case(id) || a.content_id.eq_ignore_ascii_case(&decoded)))
}

impl Message {
    /// The text of its body as the reading pane shows it ([`Message::shown`]).
    pub fn shown_text(&self) -> Cow<'_, str> {
        self.shown().text
    }

    /// What its body says to everyone who isn't the reading pane ([`mailcraft_html::shown`]): an
    /// agent, search, a rule read this as what the message says. Its HTML as text, else its text
    /// part, never the one the owner isn't shown, nor words one pane width or theme hides; with
    /// why something was left out, when it was. Nothing while its HTML is kept outside memory
    /// ([`Message::html_kept`]): bring it in first, or give it ([`Message::shown_text_of`]).
    /// Worked out once for a body and remembered ([`remembered`]).
    pub fn shown(&self) -> mailcraft_html::Shown<'_> {
        if self.html_kept() {
            return mailcraft_html::Shown { text: Cow::Borrowed(""), withheld: None };
        }
        self.shown_of(self.body.html.as_deref(), &self.body.text)
    }

    /// [`Message::shown_text`] of the body whose HTML is `html` and text part `text` (read from
    /// where they are kept), remembered as for the body in memory: the same body read from disk
    /// for the word index is found as worked out when it came.
    pub fn shown_text_of<'a>(&self, html: Option<&str>, text: &'a str) -> Cow<'a, str> {
        self.shown_of(html, text).text
    }

    /// Whether what the reading pane shows of its body may hold each of the search words
    /// `wanted` (folded, as [`crate::words::words`] makes them), told cheaply, without reading its
    /// HTML as the pane does: `false` only when its HTML and text part can't make one of them.
    /// A search with no word index at hand passes over most bodies so ([`crate::search`]).
    pub fn may_show(&self, wanted: &[String]) -> bool {
        let Some(html) = self.body.html.as_deref() else { return true };
        // Words the reading of HTML makes up itself (a list's `a.`, `iv.` or `1000.`, a link's
        // `mailto:` or `https://`, a host's `xn--` form) are looked for the long way.
        let made_up = |w: &str| {
            w.chars().count() < 4
                || w.chars().all(|c| "ivxlcdm".contains(c))
                || w.chars().all(|c| c.is_ascii_digit())
                || ["mailto", "https", "http", "tel", "xn"].iter().any(|m| m.starts_with(w) || w.starts_with(m))
        };
        if wanted.is_empty() || wanted.iter().any(|w| made_up(w)) {
            return true;
        }
        // Remembered already: no cheaper way.
        let parts = self.attachments.iter().filter(|a| !a.content_id.is_empty()).map(|a| (a.content_id.as_str(), is_picture_part(a)));
        if remembered::get(&remembered::key(&self.body.text, html, parts)).is_some() {
            return true;
        }
        // Each word of the text it shows is letters of its text between tags, of its tags (an alt
        // text, an address), or of its text part, with what stands between them taken away.
        // (Each looked at only while some word isn't found yet.)
        let mut missing: Vec<&str> = wanted.iter().map(String::as_str).collect();
        let mut look = |text: &str| {
            let pool = crate::words::squeezed(text);
            missing.retain(|w| !pool.contains(w));
            missing.is_empty()
        };
        if look(&mailcraft_html::unescape(&without_tags(html))) || look(&self.body.text) {
            return true;
        }
        let unescaped = mailcraft_html::unescape(html);
        look(&unescaped) || (unescaped.contains('%') && look(&percent_decode(&unescaped)))
    }

    fn shown_of<'a>(&self, html: Option<&str>, text: &'a str) -> mailcraft_html::Shown<'a> {
        let Some(html) = html else { return mailcraft_html::Shown { text: Cow::Borrowed(text), withheld: None } };
        let parts = self.attachments.iter().filter(|a| !a.content_id.is_empty()).map(|a| (a.content_id.as_str(), is_picture_part(a)));
        let key = remembered::key(text, html, parts);
        if let Some((shown, withheld)) = remembered::get(&key) {
            let text = shown.map_or(Cow::Borrowed(text), |t| Cow::Owned(t.to_string()));
            return mailcraft_html::Shown { text, withheld };
        }
        remembered::count_worked();
        let shown = mailcraft_html::shown(Some(html), text, CAN_DOWNLOAD, |src| part(self, src).map(is_picture_part));
        // (Remembered as the text part only when it is the text part itself.)
        let text_part = matches!(&shown.text, Cow::Borrowed(t) if std::ptr::eq(t.as_ptr(), text.as_ptr()) && t.len() == text.len());
        remembered::put(key, if text_part { None } else { Some(&shown.text) }, shown.withheld);
        shown
    }

    /// Whether its HTML is kept outside memory and not brought in ([`crate::KeptBody::html`]):
    /// the text the pane shows of it isn't here, and its text part, which may say something else,
    /// is not read in its place.
    pub fn html_kept(&self) -> bool {
        self.body.html.is_none() && self.kept.as_deref().is_some_and(|k| k.html.is_some())
    }
}

/// The shown text of the bodies read lately ([`Message::shown`]), so that a search, each rule of a
/// run and each condition of a rule don't work it out again: one cache for the program, by a
/// digest of the body, at most [`remembered::BUDGET`] bytes, the least lately used going first.
pub mod remembered {
    use std::collections::HashMap;
    use std::hash::{BuildHasher, Hash, Hasher, RandomState};
    use std::sync::{Arc, Mutex, OnceLock};

    use mailcraft_html::Withheld;

    /// Most bytes of shown text remembered, with [`ENTRY`] more for each body: the text of some
    /// 15,000 messages (10,000 in the browser), so that a search through them with no word index
    /// at hand reads each once, not on every refresh.
    pub const BUDGET: usize = if cfg!(target_arch = "wasm32") { 32 } else { 48 } * 1024 * 1024;

    /// What one remembered body costs besides its text.
    const ENTRY: usize = 96;

    /// A body: two digests of it, each with a key of its own chosen at random for the run (so
    /// that a sender can't make two bodies alike), and the lengths of its text and HTML.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct Key(u64, u64, usize, usize);

    type Entry = (Option<Arc<str>>, Option<Withheld>, u64);

    /// Bodies' shown text, at most [`BUDGET`] bytes: the program's ([`get`], [`put`]), or one of
    /// a test's own.
    #[derive(Default)]
    pub struct Cache {
        map: HashMap<Key, Entry>,
        bytes: usize,
        tick: u64,
    }

    impl Cache {
        /// What is remembered for `key`: its text (`None`: the text part) and why some was left out.
        pub fn get(&mut self, key: &Key) -> Option<(Option<Arc<str>>, Option<Withheld>)> {
            self.tick = self.tick.wrapping_add(1);
            let tick = self.tick;
            let entry = self.map.get_mut(key)?;
            entry.2 = tick;
            Some((entry.0.clone(), entry.1))
        }

        /// Remember `text` (`None`: the text part) for `key`. One larger than a quarter of the
        /// budget isn't remembered; past the budget, the least lately used go until three quarters
        /// is left.
        pub fn put(&mut self, key: Key, text: Option<&str>, withheld: Option<Withheld>) {
            let size = cost(text);
            if size > BUDGET / 4 {
                return;
            }
            self.tick = self.tick.wrapping_add(1);
            if let Some(old) = self.map.insert(key, (text.map(Arc::from), withheld, self.tick)) {
                self.bytes = self.bytes.saturating_sub(cost(old.0.as_deref()));
            }
            self.bytes = self.bytes.saturating_add(size);
            if self.bytes > BUDGET {
                let mut by_use: Vec<(u64, Key, usize)> = self.map.iter().map(|(k, v)| (v.2, *k, cost(v.0.as_deref()))).collect();
                by_use.sort_unstable_by_key(|(used, _, _)| *used);
                for (_, k, size) in by_use {
                    if self.bytes <= BUDGET / 4 * 3 {
                        break;
                    }
                    self.map.remove(&k);
                    self.bytes = self.bytes.saturating_sub(size);
                }
            }
        }

        /// How many bytes it holds, with [`ENTRY`] for each body.
        pub fn bytes(&self) -> usize {
            self.bytes
        }
    }

    fn seeds() -> &'static (RandomState, RandomState) {
        static SEEDS: OnceLock<(RandomState, RandomState)> = OnceLock::new();
        SEEDS.get_or_init(|| (RandomState::new(), RandomState::new()))
    }

    fn cache() -> &'static Mutex<Cache> {
        static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
        CACHE.get_or_init(|| Mutex::new(Cache::default()))
    }

    /// The key of the body with text part `text`, HTML `html`, and these parts.
    /// (Each part: its content id, and whether it is a picture.)
    pub fn key<'a>(text: &str, html: &str, parts: impl Iterator<Item = (&'a str, bool)> + Clone) -> Key {
        let digest = |seed: &RandomState| {
            let mut h = seed.build_hasher();
            text.hash(&mut h);
            html.hash(&mut h);
            for part in parts.clone() {
                part.hash(&mut h);
            }
            h.finish()
        };
        let (a, b) = seeds();
        Key(digest(a), digest(b), text.len(), html.len())
    }

    fn cost(text: Option<&str>) -> usize {
        text.map_or(0, str::len).saturating_add(ENTRY)
    }

    std::thread_local! {
        /// How many bodies this thread worked out rather than found remembered (for the tests).
        static WORKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// How many bodies this thread worked out rather than found remembered ([`Message::shown`](crate::Message::shown)).
    pub fn worked() -> usize {
        WORKED.with(std::cell::Cell::get)
    }

    pub(crate) fn count_worked() {
        WORKED.with(|n| n.set(n.get().saturating_add(1)));
    }

    /// [`Cache::get`] of the program's cache.
    pub fn get(key: &Key) -> Option<(Option<Arc<str>>, Option<Withheld>)> {
        cache().lock().ok()?.get(key)
    }

    /// [`Cache::put`] into the program's cache.
    pub fn put(key: Key, text: Option<&str>, withheld: Option<Withheld>) {
        if let Ok(mut c) = cache().lock() {
            c.put(key, text, withheld);
        }
    }

    /// How many bytes the program's cache holds.
    pub fn bytes() -> usize {
        cache().lock().map_or(0, |c| c.bytes())
    }
}

/// `html` without its tags and comments, what is between them run together: a tag starts at a
/// `<` before a letter, `/`, `!` or `?` (any other `<` is text, as HTML reads it) and ends at the
/// first `>` outside an attribute value quoted after its `=`; a comment (`<!--`) ends at `-->`.
fn without_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(c) = rest.chars().next() {
        let next = rest.get(c.len_utf8()..).unwrap_or_default();
        if c != '<' || !next.starts_with(|n: char| n.is_ascii_alphabetic() || matches!(n, '/' | '!' | '?')) {
            out.push(c);
            rest = next;
            continue;
        }
        if let Some(comment) = next.strip_prefix("!--") {
            rest = comment.find("-->").and_then(|end| comment.get(end + 3..)).unwrap_or_default();
            continue;
        }
        // To the `>` that ends the tag, past values quoted right after their `=`.
        let (mut quote, mut after_equals) = (None, false);
        let end = next.char_indices().find(|&(_, ch)| match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                }
                false
            }
            None if (ch == '"' || ch == '\'') && after_equals => {
                quote = Some(ch);
                false
            }
            None => {
                if !ch.is_whitespace() {
                    after_equals = ch == '=';
                }
                ch == '>'
            }
        });
        rest = end.and_then(|(at, _)| next.get(at + 1..)).unwrap_or_default();
    }
    out
}

/// `%40` and the like decoded; anything that isn't a valid escape, or doesn't give UTF-8, is left.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        let escape = (b == b'%').then(|| text.get(i + 1..i + 3)).flatten().and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escape {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}
