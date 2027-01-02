//! Getting a video file into the page that draws the presentation.
//!
//! A picture from the library travels into the page as a `data:` URL — read,
//! base64-encoded and pasted into the markup. See [`crate::logic::images`].
//! That cannot be done with a video, for two reasons that both matter:
//!
//! * A service video is tens or hundreds of megabytes, and base64 makes it a
//!   third larger again. Building that string blocks whatever thread it happens
//!   on and the result has to be held in memory twice over.
//! * A `data:` URL cannot be seeked into. The whole thing has to arrive before
//!   anything can be played, and jumping to the middle means decoding
//!   everything before it. A presenter jumping to a position is exactly what
//!   the console is for.
//!
//! So the file is *served* instead, and the web view fetches the parts it wants
//! with range requests, as it would from any web server. On the desktop that
//! server is [`dioxus::desktop::use_asset_handler`], which answers requests
//! from the page's own origin without a socket being involved.
//!
//! Except on the WebKitGTK platforms, which will not play media from the
//! custom URI scheme the page itself is served from — there the same bytes go
//! over a socket on the loopback interface instead. Both servers answer with
//! [`answer_video_request`], so what is sent is the same either way; which of
//! them a slide asks is the difference between [`video_url`] and
//! [`video_source_url`], and the reason is in [`crate::logic::video_server`].
//!
//! The path is carried in the URL rather than in a table of open files, so a
//! window that is opened later — the projection, the presenter console — can
//! resolve a slide it was handed without asking anyone first.

/// The name the asset handler is registered under, and the first segment of
/// every URL it answers.
pub const VIDEO_HANDLER: &str = "cantara-video";

/// Where the page should fetch the video at `path` from.
///
/// The path is percent-encoded into one segment: a library path holds spaces,
/// `#`, `?` and — on Windows — backslashes and a drive letter, and every one of
/// those means something else in a URL.
///
/// This is the *path* a request arrives at, which is what both servers read.
/// What goes into the element's `src` is [`video_source_url`], and on some
/// platforms that is not the same thing.
pub fn video_url(path: &str) -> String {
    format!("/{VIDEO_HANDLER}/{}", encode_path(path))
}

/// What to put in a `<video>`'s `src` for the video at `path`.
///
/// Everywhere but the WebKitGTK platforms this is [`video_url`] as it stands:
/// a path on the page's own origin, answered by the asset handler in
/// [`crate::components::video_host`].
///
/// WebKitGTK will not play media from a custom URI scheme at all. The page is
/// served from `dioxus://index.html/`, and a `<video>` pointed anywhere on
/// that origin fails before a single byte is asked for — the media player
/// reports `FormatError` and the element never issues the request, so there is
/// nothing the handler could have answered differently. That is why the Linux
/// build has a server on the loopback interface instead, and why this returns
/// an absolute `http://127.0.0.1:…` URL there. See
/// [`crate::logic::video_server`].
pub fn video_source_url(path: &str) -> String {
    // A video of a shared presentation, or of a server library in the
    // browser, plays from the server. See [`crate::logic::server::media_url`].
    #[cfg(target_arch = "wasm32")]
    if let Some(url) = crate::logic::server::media_url(path) {
        return url;
    }

    let url = video_url(path);

    #[cfg(all(
        feature = "desktop",
        not(any(target_os = "windows", target_os = "macos"))
    ))]
    if let Some(origin) = crate::logic::video_server::origin() {
        return format!("{origin}{url}");
    }

    url
}

/// The path a [`video_url`] was built from, or `None` when the URL is not one
/// of ours.
#[cfg(feature = "network")]
pub fn path_of_video_url(url: &str) -> Option<String> {
    let prefix = format!("/{VIDEO_HANDLER}/");
    let encoded = url.strip_prefix(&prefix).or_else(|| {
        // The web view hands the handler a whole URL rather than a path, so the
        // origin in front of it has to be tolerated.
        url.split_once(&prefix).map(|(_, rest)| rest)
    })?;
    // A query string is not part of the path. Nothing adds one today, but a
    // cache-buster is the obvious next thing to want.
    let encoded = encoded.split(['?', '#']).next().unwrap_or(encoded);
    decode_path(encoded)
}

/// Percent-encodes everything that is not plainly safe in a URL segment.
///
/// Deliberately strict — the unreserved set of RFC 3986 and nothing else. A
/// library path is user data, and guessing at which of the reserved characters
/// this particular web view will tolerate is how a file with a `#` in its name
/// stops playing.
fn encode_path(path: &str) -> String {
    let mut encoded = String::with_capacity(path.len());
    for byte in path.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(*byte as char)
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// The other half of [`encode_path`].
///
/// `None` when the text is not something that function produced: a truncated
/// escape, or bytes that are not UTF-8 once put back together.
#[cfg(feature = "network")]
fn decode_path(encoded: &str) -> Option<String> {
    let bytes = encoded.as_bytes();
    let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == b'%' {
            let digits = encoded.get(index + 1..index + 3)?;
            decoded.push(u8::from_str_radix(digits, 16).ok()?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }

    String::from_utf8(decoded).ok()
}

// ── Serving the file in pieces ───────────────────────────────────────────────

/// The piece of a file a `Range` header asks for, as inclusive byte offsets.
///
/// Only a build that serves a video over HTTP has any use for one, and that is
/// the stream server.
#[cfg(feature = "network")]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ByteRange {
    pub start: u64,
    /// Inclusive, as HTTP counts it: `bytes=0-0` is the first byte.
    pub end: u64,
}

#[cfg(feature = "network")]
impl ByteRange {
    /// How many bytes this covers.
    pub fn length(self) -> u64 {
        self.end - self.start + 1
    }

    /// The whole of a file of this size.
    pub fn whole(length: u64) -> Option<ByteRange> {
        (length > 0).then(|| ByteRange {
            start: 0,
            end: length - 1,
        })
    }
}

/// What a `Range` header asks for, clamped to a file of `length` bytes.
///
/// Only a single range is honoured. A browser asking for several at once wants
/// a `multipart/byteranges` reply, and no video element does that — they ask
/// for one piece, play it, and ask for the next. Answering a multi-range
/// request with the whole file is allowed and is what happens here.
///
/// `None` means the request cannot be satisfied and the caller should say so
/// with `416`: an unreadable header, or a start beyond the end of the file. It
/// deliberately does *not* mean "send the whole thing" — a player that asked to
/// start at ten minutes and silently got the beginning would play the wrong
/// part of the video.
#[cfg(feature = "network")]
pub fn parse_byte_range(header: &str, length: u64) -> Option<ByteRange> {
    if length == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    // The first of several, if several were asked for.
    let spec = spec.split(',').next()?.trim();
    let (from, to) = spec.split_once('-')?;

    let range = match (from.trim(), to.trim()) {
        // `bytes=-500`: the *last* 500 bytes. Which is how a player finds the
        // index at the end of an MP4 that was not prepared for streaming, so it
        // is not an exotic case at all.
        ("", suffix) => {
            let wanted: u64 = suffix.parse().ok()?;
            if wanted == 0 {
                return None;
            }
            ByteRange {
                start: length.saturating_sub(wanted),
                end: length - 1,
            }
        }
        // `bytes=100-`: from there to the end.
        (start, "") => {
            let start: u64 = start.parse().ok()?;
            ByteRange {
                start,
                end: length - 1,
            }
        }
        // `bytes=100-200`, clamped: a player may ask past the end, and the
        // answer to that is the rest of the file rather than an error.
        (start, end) => {
            let start: u64 = start.parse().ok()?;
            let end: u64 = end.parse().ok()?;
            ByteRange {
                start,
                end: end.min(length - 1),
            }
        }
    };

    // A start past the end of the file is the one thing worth refusing.
    (range.start < length && range.start <= range.end).then_some(range)
}

// ── Answering a request for a piece of a video ───────────────────────────────

/// What a request for a video is answered with: a status, the headers that go
/// with it, and the bytes.
///
/// Neither `wry`'s nor `axum`'s idea of a response, because both servers that
/// hand out a video build one of these — the asset handler in
/// [`crate::components::video_host`] and the loopback server in
/// [`crate::logic::video_server`]. Deciding *what* to send in one place is the
/// only way the two cannot answer the same request differently.
#[cfg(feature = "network")]
pub struct VideoAnswer {
    pub status: u16,
    /// Complete, in the order they should be written.
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

/// What a presentation is served as. The program in the page that reads it
/// looks inside and does not ask.
#[cfg(feature = "network")]
const LAYERED_PRESENTATION: &str = "application/octet-stream";

/// What an answer is read from: a file, or bytes in memory.
#[cfg(feature = "network")]
pub trait ReadAndSeek: std::io::Read + std::io::Seek + Send {}

#[cfg(feature = "network")]
impl<T: std::io::Read + std::io::Seek + Send> ReadAndSeek for T {}

/// An answer whose body has not been read yet.
#[cfg(feature = "network")]
pub struct OpenVideo {
    pub status: u16,
    /// Complete, in the order they should be written.
    pub headers: Vec<(&'static str, String)>,
    /// Standing at the first byte to send, and how many there are.
    pub body: Option<(Box<dyn ReadAndSeek>, u64)>,
}

#[cfg(feature = "network")]
impl OpenVideo {
    /// An answer that is nothing but its status.
    fn status(status: u16) -> OpenVideo {
        OpenVideo {
            status,
            headers: Vec::new(),
            body: None,
        }
    }
}

/// How much of a file is in memory for each browser that is being sent it.
#[cfg(feature = "network")]
const PIECE: u64 = 256 * 1024;

/// `length` bytes of `source`, read as they are sent.
///
/// What answers the network must not hold what it sends: a video is as large
/// as it likes to be, and a handful of browsers asking for all of it at once
/// was as many copies of it in memory. The next piece is read when the last
/// one has gone out, and not on a thread that others are waiting for.
#[cfg(feature = "network")]
pub fn in_pieces(source: Box<dyn ReadAndSeek>, length: u64) -> axum::body::Body {
    use std::io::Read;

    axum::body::Body::from_stream(futures_util::stream::try_unfold(
        (source, length),
        |(mut source, left)| async move {
            if left == 0 {
                return Ok::<_, std::io::Error>(None);
            }
            tokio::task::spawn_blocking(move || {
                let mut piece = vec![0u8; left.min(PIECE) as usize];
                source.read_exact(&mut piece)?;
                let left = left - piece.len() as u64;
                Ok(Some((axum::body::Bytes::from(piece), (source, left))))
            })
            .await
            .map_err(std::io::Error::other)?
        },
    ))
}

/// The answer to [`open_video_request`] with all of its body, for a window of
/// this program, which takes nothing else.
#[cfg(feature = "network")]
pub fn answer_video_request(url_path: &str, range: Option<&str>) -> VideoAnswer {
    use std::io::Read;

    let open = open_video_request(url_path, range);
    let mut body = Vec::new();
    if let Some((mut source, length)) = open.body {
        body = vec![0u8; length as usize];
        if source.read_exact(&mut body).is_err() {
            return VideoAnswer {
                status: 500,
                headers: Vec::new(),
                body: Vec::new(),
            };
        }
    }
    VideoAnswer {
        status: open.status,
        headers: open.headers,
        body,
    }
}

/// What to send back for a request for `url_path`, asking for `range`.
///
/// `url_path` is the path a [`video_url`] produced, with or without an origin
/// in front of it; `range` is the request's `Range` header, if it carried one.
#[cfg(feature = "network")]
pub fn open_video_request(url_path: &str, range: Option<&str>) -> OpenVideo {
    use std::io::SeekFrom;

    let Some(file_path) = path_of_video_url(url_path) else {
        return OpenVideo::status(400);
    };

    let file_path = std::path::PathBuf::from(&file_path);
    // The URL says which file, and the URL came back out of the web view.
    // Only something that is a video by its name is served: this can otherwise
    // be asked for any file the user running Cantara can read, and the page
    // that asks is not necessarily one Cantara wrote — a video slide could
    // name a path that arrived in an imported running order.
    //
    // And a PDF, which the viewer in the page reads the same way: in pieces,
    // from the file, rather than being handed all of it. See
    // [`crate::logic::pdf`].
    let mime = match crate::logic::sourcefiles::SourceFileType::of(
        &file_path.file_name().unwrap_or_default().to_string_lossy(),
    ) {
        Some(crate::logic::sourcefiles::SourceFileType::Video) => {
            crate::logic::sourcefiles::mime_type_of_video(
                &file_path.file_name().unwrap_or_default().to_string_lossy(),
            )
        }
        Some(crate::logic::sourcefiles::SourceFileType::Pdf) => "application/pdf",
        Some(crate::logic::sourcefiles::SourceFileType::Presentation) => LAYERED_PRESENTATION,
        _ => return OpenVideo::status(403),
    };

    // What the page is given of a presentation is not the file but the one
    // made from it, which exists in memory alone. See [`crate::logic::office`].
    let deck = (mime == LAYERED_PRESENTATION)
        .then(|| crate::logic::office::deck(&file_path.to_string_lossy()));
    let mut source: Box<dyn ReadAndSeek> = match deck {
        Some(Some(deck)) => Box::new(std::io::Cursor::new(deck.layered.clone())),
        Some(None) => return OpenVideo::status(404),
        None => match std::fs::File::open(&file_path) {
            Ok(file) => Box::new(file),
            Err(_) => return OpenVideo::status(404),
        },
    };
    let Ok(length) = source.seek(SeekFrom::End(0)) else {
        return OpenVideo::status(404);
    };

    // No `Range` means the whole file, and that is a `200`. A `Range` that
    // cannot be satisfied is a `416` rather than the whole file, or a player
    // that asked to start ten minutes in would play the beginning and nobody
    // would know why.
    let (wanted, partial) = match range {
        Some(header) => match parse_byte_range(header, length) {
            Some(wanted) => (wanted, true),
            None => {
                return OpenVideo {
                    status: 416,
                    headers: vec![("Content-Range", format!("bytes */{length}"))],
                    body: None,
                };
            }
        },
        None => match ByteRange::whole(length) {
            Some(whole) => (whole, false),
            // A file of no bytes has no first byte either. Fabricating a
            // one-byte range here meant the read below failed and the answer
            // was a 500 — an internal error reported for a file that is simply
            // empty, which is a wrong thing to go looking for.
            None => return OpenVideo::status(404),
        },
    };

    if source.seek(SeekFrom::Start(wanted.start)).is_err() {
        return OpenVideo::status(500);
    }

    let mut headers = vec![
        ("Content-Type", mime.to_string()),
        // Without this a web view will not seek at all: it takes the absence
        // of the header to mean the whole file or nothing.
        ("Accept-Ranges", "bytes".to_string()),
        ("Content-Length", wanted.length().to_string()),
    ];
    if partial {
        headers.push((
            "Content-Range",
            format!("bytes {}-{}/{}", wanted.start, wanted.end, length),
        ));
    }

    OpenVideo {
        status: if partial { 206 } else { 200 },
        headers,
        body: Some((source, wanted.length())),
    }
}

// ── Telling the element what to do ───────────────────────────────────────────
//
// Everything a video slide *is* — which file, whether it starts by itself,
// whether it repeats, whether it is muted — is an attribute, and Dioxus writes
// attributes. Everything a video slide *does* — play, pause, jump to a
// position — is a method on the element, and there is no Rust API for those.
//
// So this is the one part of the feature that is a script, for the same reason
// the PDF viewer and the notation engraver are: the capability exists only
// behind a JavaScript call. It is kept to two short scripts, generated here
// where they can be tested, rather than pasted into the components.

/// The script that brings the video of the detail view into line with its
/// playback. The one of a presentation has [`stand_script`].
///
/// Written to be safe to run at any time and as often as anything likes: it
/// only touches what is already wrong. A `play()` on an element that is already
/// playing restarts nothing, but assigning `currentTime` on every tick would
/// stutter the picture, hence the comparisons.
pub fn control_script(playing: bool, muted: bool, volume: f64, seek_to: Option<f64>) -> String {
    let seek = match seek_to {
        // Half a second of slack: the position is reported back a few times a
        // second, so an exact comparison would seek on every tick and a video
        // that is merely running would never be left alone.
        Some(seconds) => format!(
            "if (Math.abs(v.currentTime - {seconds:.3}) > 0.5) {{ v.currentTime = {seconds:.3}; }}"
        ),
        None => String::new(),
    };

    format!(
        "(function() {{
            var v = document.querySelector('.{LIVE_CLASS}');
            if (!v) {{ return; }}
            {seek}
            v.muted = {muted};
            v.volume = {volume:.3};
            if ({playing}) {{
                if (v.paused) {{ var p = v.play(); if (p) {{ p.catch(function() {{}}); }} }}
            }} else if (!v.paused) {{
                v.pause();
            }}
        }})();"
    )
}

/// The class the one element that is *being* operated carries.
///
/// Everything that plays, pauses, seeks or reads a position finds its element
/// by this, so there is exactly one of them in a window. A window that shows
/// the same video somewhere else as well — the console's overview draws the
/// slide that is up as a thumbnail — gives that one [`MIRROR_CLASS`] instead.
pub const LIVE_CLASS: &str = "slide-video-live";

/// The class a second view of the same video carries.
///
/// It takes no commands and makes no sound. It is told, a few times a second,
/// where the one that is playing has got to, and catches up when it has
/// drifted — the same arrangement the other *window* uses, in one window. See
/// [`mirror_script`].
pub const MIRROR_CLASS: &str = "slide-video-mirror";

/// The script that brings a mirrored video into line with the one that is
/// playing.
///
/// Silent whatever the operator set: the mirror is a picture of what is
/// running, and two elements playing the same sound in one window is the
/// flanging echo that [`AudioOwner`] exists to prevent.
///
/// The same slack as a following window gets, and for the same reason: two
/// decoders on two clocks are a few frames apart as a matter of course, and
/// correcting that several times a second stutters the picture rather than
/// steadying it.
pub fn mirror_script(seconds: f64, playing: bool) -> String {
    format!(
        "(function() {{
            var v = document.querySelector('.{MIRROR_CLASS}');
            if (!v) {{ return; }}
            v.muted = true;
            if (Math.abs(v.currentTime - {seconds:.3}) > {DRIFT_TOLERANCE}) {{
                v.currentTime = {seconds:.3};
            }}
            if ({playing}) {{
                if (v.paused) {{ var p = v.play(); if (p) {{ p.catch(function() {{}}); }} }}
            }} else if (!v.paused) {{
                v.pause();
            }}
        }})();"
    )
}

/// The script that makes the element pick up the file it has just been pointed
/// at.
///
/// Changing the `src` of a `<source>` does nothing by itself: a `<video>` reads
/// its sources once, when it loads, and goes on playing what it already has.
/// Opening a second clip in the detail view therefore left the first one on
/// screen — the right name above a picture from the wrong file. `load()` is
/// what tells it to look again.
///
/// It also rewinds, because the element that is being pointed at a new file is
/// the same one that was some way into the last, and a video that opens at
/// 0:16 of nothing is worse than one that opens at its beginning.
pub fn reload_script() -> String {
    format!(
        "(function() {{
            var v = document.querySelector('.{LIVE_CLASS}');
            if (!v) {{ return; }}
            v.pause();
            v.currentTime = 0;
            v.load();
        }})();"
    )
}

/// The script that asks the element where it has got to.
///
/// Returns `[position, duration, playing]`, or nothing when there is no video
/// on screen. For the detail view, which plays a video by itself; the one of a
/// presentation is asked by [`stand_script`].
pub fn report_script() -> String {
    format!(
        "return (function() {{
            var v = document.querySelector('.{LIVE_CLASS}');
            if (!v) {{ return null; }}
            return [v.currentTime, isFinite(v.duration) ? v.duration : 0, !v.paused];
        }})();"
    )
}

/// What a window wants of the video on its slide.
#[derive(serde::Serialize, Clone, Copy, PartialEq, Debug)]
pub struct Wanted {
    pub playing: bool,
    pub muted: bool,
    pub volume: f64,
    /// Where it has to be, in seconds, if that is not up to the element.
    pub at: Option<f64>,
    /// How far from there it is left alone.
    pub slack: f64,
    /// Whether somebody has just asked for it to play. A video that has run to
    /// its end starts over for them, and for nobody else.
    pub pressed: bool,
}

/// How the video on the slide of a window stands.
#[derive(serde::Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Standing {
    pub position: f64,
    /// `0.0` until the browser has found out.
    pub duration: f64,
    pub playing: bool,
    pub ended: bool,
    /// Whether the browser has read enough of the file to go anywhere in it.
    pub ready: bool,
    /// Whether the file could not be read. It is asked for again by itself.
    pub missing: bool,
    /// Whether the browser plays it without the sound, or not at all, until
    /// the page has been touched.
    pub silenced: bool,
}

/// The script that brings the video on the slide into line with `wanted`, and
/// says how it stands afterwards: a [`Standing`], or nothing where the window
/// has no such video.
///
/// Meant to be run several times a second, because what it does can fail for
/// reasons that pass: the element is not there yet, the file has not arrived,
/// the browser refuses. What is right already is left alone.
///
/// A browser plays nothing that makes a sound in a page nobody has touched,
/// and a page that was opened for somebody — the projection, a shared link —
/// is one of those. The picture matters more than the sound, so the video then
/// runs silently, until the first click or key in that page.
pub fn stand_script(wanted: &Wanted) -> String {
    let wanted = serde_json::to_string(wanted).unwrap_or_else(|_| "{}".to_string());
    format!(
        "return (function(wanted) {{
            var v = document.querySelector('.{LIVE_CLASS}');
            if (!v) {{ return null; }}

            function play() {{
                var asked = v.play();
                if (!asked) {{ return; }}
                asked.catch(function(error) {{
                    if (!error || error.name !== 'NotAllowedError') {{ return; }}
                    v.dataset.silenced = 'yes';
                    if (v.muted) {{ return; }}
                    v.muted = true;
                    var again = v.play();
                    if (again) {{ again.catch(function() {{}}); }}
                }});
            }}

            if (!window.cantaraSoundAllowed) {{
                window.cantaraSoundAllowed = function() {{
                    var held = document.querySelector('.{LIVE_CLASS}');
                    if (!held || !held.dataset.silenced) {{ return; }}
                    delete held.dataset.silenced;
                    held.muted = held.dataset.muted === 'yes';
                    if (held.dataset.playing === 'yes' && held.paused && !held.ended) {{
                        var asked = held.play();
                        if (asked) {{ asked.catch(function() {{}}); }}
                    }}
                }};
                ['click', 'keydown', 'touchend'].forEach(function(name) {{
                    document.addEventListener(name, window.cantaraSoundAllowed, true);
                }});
            }}
            v.dataset.muted = wanted.muted ? 'yes' : 'no';
            v.dataset.playing = wanted.playing ? 'yes' : 'no';

            var missing = !!v.error || v.networkState === 3;
            if (missing) {{
                var tries = Number(v.dataset.tries || 0);
                var now = Date.now();
                if (!v.dataset.next) {{
                    v.dataset.next = now + 1000;
                }} else if (now >= Number(v.dataset.next)) {{
                    v.dataset.tries = tries + 1;
                    v.dataset.next = now + Math.min(1000 * Math.pow(2, tries), 15000);
                    var stood = Number(v.dataset.stood || 0);
                    if (stood > 0) {{
                        v.addEventListener('loadedmetadata', function() {{
                            v.currentTime = stood;
                        }}, {{ once: true }});
                    }}
                    v.load();
                }}
            }} else if (v.readyState >= 1) {{
                delete v.dataset.tries;
                delete v.dataset.next;
            }}

            var ready = v.readyState >= 1 && !missing;
            if (ready && wanted.at !== null && Math.abs(v.currentTime - wanted.at) > wanted.slack) {{
                v.currentTime = wanted.at;
            }}
            var muted = wanted.muted || !!v.dataset.silenced;
            if (v.muted !== muted) {{ v.muted = muted; }}
            if (v.volume !== wanted.volume) {{ v.volume = wanted.volume; }}
            if (wanted.playing) {{
                if (v.paused && !missing && (wanted.pressed || !v.ended)) {{ play(); }}
            }} else if (!v.paused) {{
                v.pause();
            }}

            if (ready) {{ v.dataset.stood = v.currentTime; }}
            return {{
                position: v.currentTime,
                duration: isFinite(v.duration) ? v.duration : 0,
                playing: !v.paused && !v.ended,
                ended: v.ended,
                ready: ready,
                missing: missing || !!v.dataset.tries,
                silenced: !!v.dataset.silenced && !wanted.muted,
            }};
        }})({wanted});"
    )
}

/// A length in seconds, as a clock reads it.
///
/// Used by the console and by the stream viewer, so that a service that is
/// being run from two screens does not have them counting differently.
pub fn clock(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "0:00".to_string();
    }
    let total = seconds.round() as u64;
    let (hours, minutes, secs) = (total / 3600, (total % 3600) / 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}

/// A single frame of the video at `path`, as a PNG data URL.
///
/// Cantara decodes no video itself; this asks the web view, which already has a
/// decoder and the machine's video hardware behind it. The frame is drawn into
/// a canvas that is never put on screen — the same trick
/// [`crate::logic::pdf::page_image`] uses to turn a page into a picture without
/// showing it.
///
/// A second in, rather than the first frame: a great many videos open on black,
/// and a black rectangle is not a picture of anything.
///
/// `None` when the video could not be read or the frame could not be taken.
/// Callers treat that as "no picture", not as an error worth stopping for.
#[cfg(not(target_arch = "wasm32"))]
pub async fn still_frame(path: &str) -> Option<String> {
    let url = video_source_url(path);
    // Reading a frame back out of a canvas is refused when what was drawn into
    // it came from another origin — and on the WebKitGTK platforms the video
    // does come from another origin, the loopback server rather than the
    // page's own scheme. Asking for it as a CORS request, which the server
    // allows, is what keeps the canvas readable. Only where the URL is
    // absolute: on the platforms that serve the video from the page's own
    // origin there is nothing to ask permission for.
    let cross_origin = url.starts_with("http");
    let source = serde_json::to_string(&url).ok()?;

    let cross = if cross_origin {
        "v.crossOrigin = 'anonymous';"
    } else {
        ""
    };

    let script = format!(
        "return await new Promise(function(resolve) {{
            var v = document.createElement('video');
            v.muted = true;
            v.preload = 'auto';
            {cross}
            var done = false;
            function give(value) {{ if (!done) {{ done = true; resolve(value); }} }}
            // A video that will not load must not leave the export waiting.
            setTimeout(function() {{ give(null); }}, 10000);
            v.onerror = function() {{ give(null); }};
            v.onloadeddata = function() {{
                // Past the opening black, but never past the end of a video
                // shorter than that.
                var at = isFinite(v.duration) && v.duration > 1.2 ? 1.0 : 0.0;
                v.onseeked = function() {{
                    try {{
                        var c = document.createElement('canvas');
                        c.width = v.videoWidth;
                        c.height = v.videoHeight;
                        if (!c.width || !c.height) {{ give(null); return; }}
                        c.getContext('2d').drawImage(v, 0, 0, c.width, c.height);
                        give(c.toDataURL('image/png'));
                    }} catch (e) {{ give(null); }}
                }};
                v.currentTime = at;
            }};
            v.src = {source};
        }});"
    );

    let value = dioxus::prelude::document::eval(&script).await.ok()?;
    value.as_str().map(str::to_string)
}

// ── Where the video has got to, for the whole machine ────────────────────────
//
// Two windows draw the same video slide, and each holds a `<video>` element of
// its own. Started independently they drift: two decoders on two clocks, one of
// them a scaled-down preview. Within a few minutes the console shows a
// different moment than the wall, which is exactly what the console is for
// getting right.
//
// So the window that is actually playing publishes where it is, and the others
// pull themselves onto it. That value is a property of the machine, like
// [`AudioOwner`], and lives here for the same reason: it changes several times
// a second, and putting it through the running presentation would have the two
// windows pushing their whole state at one another at that rate. The
// presentation's own `VideoPlayback` carries the *commands*, which are rare.

/// Where the video on a slide is, as the window that plays it says.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Debug)]
pub struct Playback {
    /// The number of the slide the video is on, and its file. Both, because a
    /// report that is a moment old must not be taken for one about the next
    /// slide.
    pub slide: usize,
    pub path: String,
    /// In seconds.
    pub position: f64,
    /// In seconds; `0.0` while it is not known.
    pub duration: f64,
    pub playing: bool,
    /// When that was.
    pub at: Timestamp,
}

impl Playback {
    /// Where the video is by now. It has gone on since it was last asked — but
    /// a window that has said nothing for long is not playing any more.
    fn position_at(&self, now: Timestamp) -> f64 {
        if !self.playing {
            return self.position;
        }
        let since = self.at.elapsed_at(now).as_secs_f64().min(LONGEST_SILENCE);
        let position = self.position + since;
        if self.duration > 0.0 {
            position.min(self.duration.max(self.position))
        } else {
            position
        }
    }

    fn stands(&self) -> (f64, f64, bool) {
        (
            self.position_at(Timestamp::now()),
            self.duration,
            self.playing,
        )
    }
}

/// How long the window that plays is believed without a word, in seconds. A
/// browser wakes a page in the background once a second.
const LONGEST_SILENCE: f64 = 3.0;

static PLAYBACK: Mutex<Option<Playback>> = Mutex::new(None);

/// Says where the video is. Called by the window that is playing it.
pub fn publish_position(playback: Playback) {
    #[cfg(target_arch = "wasm32")]
    other_tab::say(&playback);
    if let Ok(mut held) = PLAYBACK.lock() {
        *held = Some(playback);
    }
}

/// What was last published, by this program or by the other tab of it.
fn published() -> Option<Playback> {
    let here = PLAYBACK.lock().ok()?.clone();
    #[cfg(target_arch = "wasm32")]
    if here.is_none() || !owns_audio(AudioOwner::Console) {
        return other_tab::says().or(here);
    }
    here
}

/// Where the video is by now: the position and the length in seconds, and
/// whether it is running.
///
/// `None` while nobody plays one — a window that asks then has nothing to
/// correct itself towards and should leave its own playback alone.
pub fn published_position() -> Option<(f64, f64, bool)> {
    published().map(|playback| playback.stands())
}

/// The same for the video `running` has up. `None` as well when what was
/// published is about another slide.
pub fn published_for(running: &RunningPresentation) -> Option<(f64, f64, bool)> {
    let (slide, video) = running.current_video()?;
    published()
        .filter(|playback| playback.slide == slide && playback.path == video.video_path)
        .map(|playback| playback.stands())
}

/// Forgets where the video of `slide` was. Called when the slide is left, by
/// when the next one may have said something already — which stays.
pub fn forget_position(slide: usize) {
    if let Ok(mut held) = PLAYBACK.lock()
        && held
            .as_ref()
            .is_some_and(|playback| playback.slide == slide)
    {
        *held = None;
        #[cfg(target_arch = "wasm32")]
        other_tab::leave();
    }
}

/// The presentation tab and the console tab of the web build, which are two
/// programs: what is a static here is not one they share.
#[cfg(target_arch = "wasm32")]
mod other_tab {
    use super::{AudioOwner, LONGEST_SILENCE, Playback, Timestamp, owns_audio};
    use crate::logic::{sync::SYNC_KEY_VIDEO, web_storage};

    #[derive(serde::Serialize, serde::Deserialize)]
    struct Said {
        /// Whether the console plays it, and with it the sound.
        console: bool,
        playback: Playback,
    }

    pub fn say(playback: &Playback) {
        web_storage::write(
            SYNC_KEY_VIDEO,
            &Said {
                console: owns_audio(AudioOwner::Console),
                playback: playback.clone(),
            },
        );
    }

    fn said() -> Option<Said> {
        web_storage::read::<Said>(SYNC_KEY_VIDEO).filter(|said| {
            let since = said.playback.at.elapsed_at(Timestamp::now());
            since.as_secs_f64() < LONGEST_SILENCE
        })
    }

    pub fn says() -> Option<Playback> {
        said().map(|said| said.playback)
    }

    pub fn console_plays() -> bool {
        said().is_some_and(|said| said.console)
    }

    pub fn leave() {
        web_storage::remove(SYNC_KEY_VIDEO);
    }
}

/// Decides when somebody far away has to hear again where the video is.
///
/// They play it themselves and need to be told only what they cannot know: that
/// it was stopped, started or moved. And now and then where it is anyway, as no
/// two computers play equally fast.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct LastTold(Option<(f64, bool, Timestamp)>);

impl LastTold {
    const AT_LEAST_EVERY: std::time::Duration = std::time::Duration::from_secs(10);

    pub fn is_outdated(&self, live: Option<(f64, f64, bool)>, now: Timestamp) -> bool {
        let Some((position, _, playing)) = live else {
            return false;
        };
        let Some((told, was_playing, at)) = self.0 else {
            return true;
        };
        let since = at.elapsed_at(now);
        let expected = if was_playing {
            told + since.as_secs_f64()
        } else {
            told
        };
        playing != was_playing
            || should_correct(expected, position, playing)
            || (playing && since >= Self::AT_LEAST_EVERY)
    }

    pub fn tell(&mut self, live: Option<(f64, f64, bool)>, now: Timestamp) {
        self.0 = live.map(|(position, _, playing)| (position, playing, now));
    }

    /// Makes the next answer be yes, for somebody who has just come.
    pub fn forget(&mut self) {
        self.0 = None;
    }
}

/// How far a window may be from the one that is playing before it is pulled
/// back, in seconds.
///
/// Not zero and not small. The two decode at their own pace and one of them is
/// a scaled-down preview, so a difference of a few frames is permanent and
/// normal; correcting that would assign `currentTime` several times a second
/// and stutter the picture — which is worse than the drift it was fixing.
pub const DRIFT_TOLERANCE: f64 = 0.5;

/// The same while the video is paused. Nothing moves then, so what is shown is
/// one picture, and everybody should see the same one.
const PAUSED_TOLERANCE: f64 = 0.1;

/// How far a window may be from the one that plays.
pub fn tolerance(playing: bool) -> f64 {
    if playing {
        DRIFT_TOLERANCE
    } else {
        PAUSED_TOLERANCE
    }
}

/// Whether a window at `own` should be pulled onto `published`.
pub fn should_correct(own: f64, published: f64, playing: bool) -> bool {
    (own - published).abs() > tolerance(playing)
}

// ── Which window is allowed to make sound ───────────────────────────────────
//
// A running presentation is drawn by more than one window at a time: the
// projection the room is looking at, and the presenter console in front of the
// operator. Both draw the same slide, so both hold a `<video>` element with the
// same file in it. If both played it aloud, the room would hear the same audio
// twice, tens of milliseconds apart — which is not a doubled volume but a
// flanging echo, and it is worse than either window alone.
//
// So one of them owns the sound and the others are muted. The console owns it
// when there is one: that is where the operator is, it is where the controls
// are, and it is the window whose sound card is wired to the hall. Where there
// is no console the projection owns it, because otherwise nothing would.
//
// This is a property of the *machine*, not of a presentation or a slide, which
// is why it lives in a process-wide value rather than in any component's state.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use super::states::RunningPresentation;
use super::timer::Timestamp;

/// Which window is playing the sound.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AudioOwner {
    /// The presenter console. Claimed while one is on screen.
    Console,
    /// The window the room is looking at. What is left when there is no
    /// console.
    Projection,
}

impl AudioOwner {
    fn code(self) -> u8 {
        match self {
            AudioOwner::Console => 1,
            AudioOwner::Projection => 2,
        }
    }
}

/// Who currently owns the sound; `0` for nobody.
static AUDIO_OWNER: AtomicU8 = AtomicU8::new(0);

/// Takes the sound for this kind of window.
///
/// A console takes it from a projection that had it. A projection does *not*
/// take it from a console — that is the whole rule, and it is written here
/// rather than at the two call sites so that it cannot be half-applied.
pub fn claim_audio(owner: AudioOwner) {
    let current = AUDIO_OWNER.load(Ordering::SeqCst);
    if current == owner.code() {
        return;
    }
    if owner == AudioOwner::Projection && current == AudioOwner::Console.code() {
        return;
    }
    AUDIO_OWNER.store(owner.code(), Ordering::SeqCst);
}

/// Gives the sound up, if this kind of window is the one holding it.
///
/// Called when a console closes. Nobody owns it afterwards, and the projection
/// claims it on its next look — rather than being handed it here, because the
/// projection may have closed too.
pub fn release_audio(owner: AudioOwner) {
    let _ = AUDIO_OWNER.compare_exchange(owner.code(), 0, Ordering::SeqCst, Ordering::SeqCst);
}

/// Whether this kind of window should be playing the sound.
pub fn owns_audio(owner: AudioOwner) -> bool {
    #[cfg(target_arch = "wasm32")]
    if owner == AudioOwner::Projection && other_tab::console_plays() {
        return false;
    }
    AUDIO_OWNER.load(Ordering::SeqCst) == owner.code()
}

/// Forgets who owns the sound.
///
/// Only the tests need it: in the program the owner is claimed and released by
/// the windows themselves, and there is no moment where it has to be forced
/// back to nobody.
#[cfg(test)]
pub fn reset_audio_owner() {
    AUDIO_OWNER.store(0, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a video element actually sends, in the order it sends it: the
    /// first bytes to find out what the file is, then the end for the index,
    /// then the middle when somebody seeks.
    #[test]
    fn test_the_ranges_a_player_asks_for() {
        let length = 1_000;

        assert_eq!(
            parse_byte_range("bytes=0-", length),
            Some(ByteRange { start: 0, end: 999 }),
            "the whole file from the start"
        );
        assert_eq!(
            parse_byte_range("bytes=0-1023", length),
            Some(ByteRange { start: 0, end: 999 }),
            "asking past the end gets the rest, not an error"
        );
        assert_eq!(
            parse_byte_range("bytes=-500", length),
            Some(ByteRange {
                start: 500,
                end: 999
            }),
            "the last 500 bytes — where an MP4 keeps its index"
        );
        assert_eq!(
            parse_byte_range("bytes=200-299", length),
            Some(ByteRange {
                start: 200,
                end: 299
            }),
            "the middle, which is a seek"
        );
    }

    /// The inclusive end is the part that is easy to get wrong by one, and
    /// getting it wrong by one truncates every response.
    #[test]
    fn test_the_end_is_inclusive() {
        assert_eq!(
            parse_byte_range("bytes=0-0", 10).map(ByteRange::length),
            Some(1),
            "one byte, not zero"
        );
        assert_eq!(
            parse_byte_range("bytes=0-", 10).map(ByteRange::length),
            Some(10),
            "the whole file, not one short of it"
        );
        assert_eq!(ByteRange::whole(10), Some(ByteRange { start: 0, end: 9 }));
    }

    /// A suffix longer than the file is the whole file, not a negative offset.
    #[test]
    fn test_asking_for_more_of_the_end_than_there_is() {
        assert_eq!(
            parse_byte_range("bytes=-9999", 100),
            Some(ByteRange { start: 0, end: 99 })
        );
    }

    /// Refused rather than answered with the wrong part of the file. A player
    /// that asked to start at ten minutes and silently got the beginning would
    /// play the wrong thing, which is harder to notice than an error.
    #[test]
    fn test_a_range_that_cannot_be_satisfied_is_refused() {
        assert_eq!(
            parse_byte_range("bytes=500-", 100),
            None,
            "starts past the end"
        );
        assert_eq!(
            parse_byte_range("bytes=100-", 100),
            None,
            "starts at the end"
        );
        assert_eq!(parse_byte_range("bytes=-0", 100), None, "the last nothing");
        assert_eq!(parse_byte_range("bytes=0-", 0), None, "an empty file");
    }

    /// The header comes from outside and is parsed rather than trusted.
    #[test]
    fn test_a_header_that_makes_no_sense_is_refused() {
        for header in [
            "",
            "bytes",
            "bytes=",
            "bytes=abc-def",
            "items=0-10",
            "bytes=10-5",
            "bytes=--5",
            "bytes=99999999999999999999999999-",
        ] {
            assert_eq!(
                parse_byte_range(header, 100),
                None,
                "{header:?} should not have been read as a range"
            );
        }
    }

    /// Several ranges at once get the first one. No video element asks for
    /// more than one, and answering with `multipart/byteranges` for the sake of
    /// something that does not happen is not worth the code.
    #[test]
    fn test_several_ranges_get_the_first_one() {
        assert_eq!(
            parse_byte_range("bytes=0-99, 200-299", 1000),
            Some(ByteRange { start: 0, end: 99 })
        );
    }

    /// A clock, because a service run from two screens must not have them
    /// counting differently.
    #[test]
    fn test_the_clock_reads_as_a_clock() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(9.0), "0:09");
        assert_eq!(clock(75.0), "1:15");
        assert_eq!(clock(599.6), "10:00", "rounded, not truncated");
        assert_eq!(clock(3600.0), "1:00:00");
        assert_eq!(clock(3725.0), "1:02:05");
    }

    /// Nothing sensible is still something readable: a video whose length the
    /// browser has not worked out yet reports `NaN`, and `NaN:NaN` on the
    /// console in front of the room is worse than `0:00`.
    #[test]
    fn test_the_clock_survives_nonsense() {
        assert_eq!(clock(f64::NAN), "0:00");
        assert_eq!(clock(f64::INFINITY), "0:00");
        assert_eq!(clock(-5.0), "0:00");
    }

    /// The control script only touches what is wrong. Assigning `currentTime`
    /// on every tick — and it runs a few times a second — would stutter the
    /// picture, so a seek that is already where it was asked for does nothing.
    #[test]
    fn test_a_seek_is_only_applied_when_it_is_actually_somewhere_else() {
        let script = control_script(true, false, 1.0, Some(30.0));

        assert!(script.contains("30.000"), "the target is in the script");
        assert!(
            script.contains("Math.abs"),
            "and it is only applied when the element is not already there"
        );
    }

    /// No seek asked for, nothing about `currentTime` in the script at all —
    /// otherwise merely playing would fight the element for its position.
    #[test]
    fn test_without_a_seek_the_position_is_not_touched() {
        let script = control_script(true, false, 1.0, None);

        assert!(!script.contains("currentTime ="));
    }

    /// The two states it can put the element into.
    #[test]
    fn test_the_script_plays_and_pauses() {
        assert!(control_script(true, false, 1.0, None).contains("v.play()"));
        assert!(control_script(false, false, 1.0, None).contains("v.pause()"));
    }

    /// Muting is on the element rather than the volume being set to zero: the
    /// volume is the operator's setting and has to survive being unmuted.
    #[test]
    fn test_muting_does_not_lose_the_volume() {
        let script = control_script(true, true, 0.7, None);

        assert!(script.contains("v.muted = true"));
        assert!(script.contains("0.700"), "the volume is kept while muted");
    }

    /// The mirror in the console's overview follows the video that is
    /// playing, and is not one of the things that can command it.
    ///
    /// One element in a window is *the* video — the one that is played,
    /// paused, seeked and read from. Everything finds it by its class, so a
    /// second element showing the same file has to carry a different one or
    /// the scripts would reach whichever came first in the document.
    #[test]
    fn test_the_mirror_and_the_video_that_is_playing_are_not_the_same_element() {
        let mirror = mirror_script(30.0, true);
        let command = control_script(true, false, 1.0, None);
        let report = report_script();

        assert_ne!(LIVE_CLASS, MIRROR_CLASS);
        assert!(mirror.contains(MIRROR_CLASS));
        assert!(
            !mirror.contains(LIVE_CLASS),
            "the mirror must not be commanded as the live one"
        );
        assert!(command.contains(LIVE_CLASS) && !command.contains(MIRROR_CLASS));
        assert!(report.contains(LIVE_CLASS) && !report.contains(MIRROR_CLASS));
    }

    /// A mirror is silent whatever the operator set. It is in the same window
    /// as the element that *is* making the sound, and the same file played
    /// twice a few milliseconds apart is a flanging echo.
    #[test]
    fn test_a_mirror_makes_no_sound() {
        for playing in [true, false] {
            assert!(
                mirror_script(12.0, playing).contains("v.muted = true"),
                "a mirror that is {playing:?} still makes no sound"
            );
        }
    }

    /// It shows what the video is doing, which is both where it has got to and
    /// whether it is moving at all.
    #[test]
    fn test_the_mirror_follows_the_playing_and_the_position() {
        let running = mirror_script(42.0, true);
        assert!(running.contains("42.000"));
        assert!(running.contains("v.play()"));

        let stopped = mirror_script(42.0, false);
        assert!(stopped.contains("v.pause()"));
    }

    /// …but is left alone while it is close enough, for the reason a following
    /// window is: two decoders on two clocks are a few frames apart as a
    /// matter of course, and assigning `currentTime` several times a second
    /// stutters the picture rather than steadying it.
    #[test]
    fn test_the_mirror_is_only_pulled_back_when_it_has_drifted() {
        let script = mirror_script(42.0, true);

        assert!(script.contains("Math.abs"));
        assert!(
            script.contains(&format!("{DRIFT_TOLERANCE:.1}")),
            "the same slack a following window is given"
        );
    }

    /// A window is left alone while it is close enough. Correcting a few
    /// frames of difference would assign `currentTime` several times a second,
    /// and that stutters the picture — worse than the drift it was fixing.
    #[test]
    fn test_a_small_difference_is_left_alone() {
        assert!(!should_correct(30.0, 30.0, true));
        assert!(!should_correct(30.2, 30.0, true));
        assert!(!should_correct(29.8, 30.0, true));
    }

    /// A real difference is corrected, in either direction — a preview can be
    /// behind the wall as easily as ahead of it.
    #[test]
    fn test_a_real_difference_is_corrected() {
        assert!(should_correct(31.0, 30.0, true));
        assert!(should_correct(29.0, 30.0, true));
        assert!(
            should_correct(0.0, 300.0, true),
            "a window that never started"
        );
    }

    fn playback(slide: usize, position: f64, playing: bool) -> Playback {
        Playback {
            slide,
            path: "Clip.webm".to_string(),
            position,
            duration: 60.0,
            playing,
            at: Timestamp::now(),
        }
    }

    /// Nothing to follow before anything has been published: a window that
    /// asked then would otherwise pull itself to zero and restart the video.
    #[test]
    fn there_is_something_to_follow_from_publishing_to_forgetting() {
        let _guard = audio_lock();
        *PLAYBACK.lock().unwrap() = None;
        assert_eq!(published_position(), None);

        publish_position(playback(3, 12.5, false));
        assert_eq!(published_position(), Some((12.5, 60.0, false)));

        // The slide that is left may say so after the next one has begun.
        forget_position(2);
        assert!(published_position().is_some());
        forget_position(3);
        assert_eq!(published_position(), None);
    }

    /// The last report of a video is not one about the video after it, even
    /// where that is the same file.
    #[test]
    fn a_report_is_about_one_slide() {
        let _guard = audio_lock();
        let mut running = crate::logic::fixtures::film_service();
        let path = running.current_video().unwrap().1.video_path.clone();
        publish_position(Playback {
            path,
            ..playback(0, 12.5, false)
        });
        assert!(published_for(&running).is_some());
        running.jump_to(0, 2);
        assert_eq!(published_for(&running), None);
        *PLAYBACK.lock().unwrap() = None;
    }

    /// A video goes on between two reports, but not for ever without one.
    #[test]
    fn a_position_grows_older() {
        let said = playback(0, 10.0, true);
        let later = |ms: i64| Timestamp::from_milliseconds(said.at.milliseconds() + ms);
        assert_eq!(said.position_at(later(500)), 10.5);
        assert_eq!(said.position_at(later(60_000)), 10.0 + LONGEST_SILENCE);

        let paused = Playback {
            playing: false,
            ..said.clone()
        };
        assert_eq!(paused.position_at(later(500)), 10.0);
        let at_the_end = Playback {
            position: 59.9,
            ..said.clone()
        };
        assert_eq!(at_the_end.position_at(later(500)), 60.0);
    }

    /// A video that plays on is no news; one that was stopped, started or
    /// moved is.
    #[test]
    fn only_what_nobody_can_know_is_told_far_away() {
        let at = Timestamp::from_milliseconds;
        let mut told = LastTold::default();
        assert!(!told.is_outdated(None, at(0)), "there is no video");
        assert!(told.is_outdated(Some((0.0, 60.0, true)), at(0)));

        told.tell(Some((0.0, 60.0, true)), at(0));
        assert!(!told.is_outdated(Some((2.1, 60.0, true)), at(2_000)));
        assert!(told.is_outdated(Some((2.1, 60.0, false)), at(2_000)));
        assert!(told.is_outdated(Some((30.0, 60.0, true)), at(2_000)));
        assert!(told.is_outdated(Some((11.0, 60.0, true)), at(11_000)));

        told.tell(Some((5.0, 60.0, false)), at(0));
        assert!(!told.is_outdated(Some((5.0, 60.0, false)), at(60_000)));
        assert!(told.is_outdated(Some((5.3, 60.0, false)), at(60_000)));
        told.forget();
        assert!(told.is_outdated(Some((5.0, 60.0, false)), at(60_000)));
    }

    /// Paused, everybody sees one picture, and it should be the same one.
    #[test]
    fn a_paused_video_is_put_right_more_exactly() {
        assert!(should_correct(30.3, 30.0, false));
        assert!(!should_correct(30.05, 30.0, false));
    }

    /// The script reaches the page as text, and what it is told as JSON.
    #[test]
    fn what_is_wanted_reaches_the_script() {
        let script = stand_script(&Wanted {
            playing: true,
            muted: false,
            volume: 0.5,
            at: None,
            slack: 0.5,
            pressed: false,
        });
        assert!(script.contains(r#""playing":true,"muted":false,"volume":0.5,"at":null"#));
        assert!(!script.contains("{{"), "left over from formatting");
    }

    /// A serial guard. The owner is process-wide, so these tests are talking
    /// about the same value and must not run over one another.
    fn audio_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// With no console, the projection is what makes the sound — otherwise
    /// nothing would.
    #[test]
    fn test_the_projection_makes_the_sound_when_there_is_no_console() {
        let _guard = audio_lock();
        reset_audio_owner();

        claim_audio(AudioOwner::Projection);

        assert!(owns_audio(AudioOwner::Projection));
        assert!(!owns_audio(AudioOwner::Console));
    }

    /// A console takes the sound off the projection. Both playing aloud is the
    /// same audio twice, tens of milliseconds apart.
    #[test]
    fn test_a_console_takes_the_sound_from_the_projection() {
        let _guard = audio_lock();
        reset_audio_owner();
        claim_audio(AudioOwner::Projection);

        claim_audio(AudioOwner::Console);

        assert!(owns_audio(AudioOwner::Console));
        assert!(!owns_audio(AudioOwner::Projection));
    }

    /// …and the projection does not take it back while the console is there.
    /// The projection claims on every look, so without this rule the two would
    /// take turns and the sound would stutter between windows.
    #[test]
    fn test_the_projection_does_not_take_the_sound_back_from_a_console() {
        let _guard = audio_lock();
        reset_audio_owner();
        claim_audio(AudioOwner::Console);

        claim_audio(AudioOwner::Projection);

        assert!(
            owns_audio(AudioOwner::Console),
            "the console lost the sound"
        );
        assert!(!owns_audio(AudioOwner::Projection));
    }

    /// When the console closes, the projection can have it again.
    #[test]
    fn test_closing_the_console_gives_the_sound_back() {
        let _guard = audio_lock();
        reset_audio_owner();
        claim_audio(AudioOwner::Console);

        release_audio(AudioOwner::Console);
        assert!(!owns_audio(AudioOwner::Console));
        assert!(!owns_audio(AudioOwner::Projection), "nobody owns it yet");

        claim_audio(AudioOwner::Projection);
        assert!(owns_audio(AudioOwner::Projection));
    }

    /// Giving up something you do not hold changes nothing. A projection that
    /// closes while the console is playing must not silence the console.
    #[test]
    fn test_releasing_what_you_do_not_hold_changes_nothing() {
        let _guard = audio_lock();
        reset_audio_owner();
        claim_audio(AudioOwner::Console);

        release_audio(AudioOwner::Projection);

        assert!(owns_audio(AudioOwner::Console));
    }

    /// The one property the pair has to have: whatever goes in comes back out.
    /// Everything below is a case that broke that at some point in a URL.
    #[test]
    fn test_a_path_survives_the_round_trip() {
        for path in [
            "/home/joe/service/intro.mp4",
            // Windows, which is where most of the awkwardness lives.
            r"C:\Users\Jan Martin\Videos\Lobpreis 2026.mp4",
            // Characters that mean something in a URL.
            "/library/Was ist #1?/clip&more.webm",
            "/library/100% Freude.mp4",
            // And characters that are not ASCII at all.
            "/bibliothek/Grüße aus Köln.mp4",
            "/图书馆/视频.mp4",
        ] {
            let url = video_url(path);
            assert_eq!(
                path_of_video_url(&url).as_deref(),
                Some(path),
                "the path did not survive being put into {url}"
            );
        }
    }

    /// The encoding leaves nothing in the URL that could end the segment early
    /// or start a query — that is the whole point of being strict about it.
    #[test]
    fn test_nothing_dangerous_survives_the_encoding() {
        let url = video_url("/library/a b?c#d&e/f.mp4");

        assert!(!url.contains(' '));
        assert!(!url.contains('?'));
        assert!(!url.contains('#'));
        assert!(!url.contains('&'));
        // The one slash that is left is the handler's own.
        assert_eq!(url.matches('/').count(), 2);
    }

    /// A URL that came from somewhere else is not answered as though it were a
    /// video path: the handler serves whatever it is given, so this is what
    /// keeps it from serving the rest of the file system.
    #[test]
    fn test_a_url_that_is_not_ours_is_refused() {
        assert_eq!(path_of_video_url("/assets/main.css"), None);
        assert_eq!(path_of_video_url("/"), None);
        assert_eq!(path_of_video_url(""), None);
    }

    /// The web view hands over a whole URL rather than a bare path, and the
    /// origin in front of it changes between platforms.
    #[test]
    fn test_the_origin_in_front_of_the_path_is_tolerated() {
        let url = video_url("/library/intro.mp4");

        for origin in ["http://dioxus.localhost", "https://dioxus.localhost", ""] {
            assert_eq!(
                path_of_video_url(&format!("{origin}{url}")).as_deref(),
                Some("/library/intro.mp4"),
                "the origin {origin} was not seen through"
            );
        }
    }

    /// A query string is not part of the path.
    #[test]
    fn test_a_query_string_is_not_part_of_the_path() {
        let url = format!("{}?v=2", video_url("/library/intro.mp4"));

        assert_eq!(
            path_of_video_url(&url).as_deref(),
            Some("/library/intro.mp4")
        );
    }

    /// Half an escape is not a path. The URL is attacker-adjacent data — it
    /// comes back from the web view — so it is parsed rather than trusted.
    #[test]
    fn test_a_broken_escape_is_refused_rather_than_panicking() {
        assert_eq!(path_of_video_url(&format!("/{VIDEO_HANDLER}/%")), None);
        assert_eq!(path_of_video_url(&format!("/{VIDEO_HANDLER}/%A")), None);
        assert_eq!(path_of_video_url(&format!("/{VIDEO_HANDLER}/%ZZ")), None);
        // Valid escapes that are not valid UTF-8 together.
        assert_eq!(path_of_video_url(&format!("/{VIDEO_HANDLER}/%FF%FE")), None);
    }

    /// The page is not given the file but the presentation made from it, with
    /// a slide for each layer, and may read it in pieces.
    #[test]
    #[cfg(feature = "desktop")]
    fn a_presentation_is_served_in_layers() {
        let path = crate::logic::fixtures::presentation_path();
        let deck = crate::logic::office::deck(&path).expect("the fixture is readable");
        let address = video_url(&path);

        let whole = answer_video_request(&address, None);
        assert_eq!(whole.status, 200);
        assert!(whole.body == *deck.layered);
        assert!(whole.body != std::fs::read(&path).unwrap());

        let piece = answer_video_request(&address, Some("bytes=10-19"));
        assert_eq!(piece.status, 206);
        assert_eq!(piece.body, deck.layered[10..20]);

        let missing = video_url("/no/such.pptx");
        assert_eq!(answer_video_request(&missing, None).status, 404);
    }
}
