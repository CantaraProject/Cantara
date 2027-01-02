//! The whole program, started for the stress test in `tests/stress/`.
//!
//! The test operates a presentation for a long time while it takes monitors
//! away and puts them back, connects and cuts off browsers, and disturbs the
//! network. It lives outside this program, because all of that does. What it
//! needs from in here is a way to press what an operator presses in a window
//! Playwright cannot reach, and a way to read how things stand. That is this
//! module: the real [`App`](crate::App), and a control port beside it.
//!
//! Nothing here keeps anything in step. A command presses a button in the
//! console's page, or calls what a switch calls; how that reaches the other
//! windows and the browsers is the program's own business, and what is tested.
//!
//! `cantara --test-harness stress <folder> <control port> <stream port>`.
//! The songs are in `<folder>/library`, and the settings of the run go into
//! `<folder>` too. The names of two screens may follow, for the two views.
//! See `docs/specs/0012-stress-test.md`.
//!
//! A phone starts no program with arguments and has one window for everything.
//! There the test puts the songs and a note into the app's folder, and
//! [`begin_on_a_phone`] finds them. The rest is the same.

use std::collections::HashMap;
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Mutex, mpsc};
use std::time::Duration;

#[cfg(feature = "desktop")]
use dioxus::desktop::{DesktopContext, tao, window};
#[cfg(not(feature = "desktop"))]
use dioxus::mobile::{DesktopContext, window};
use dioxus::prelude::*;
use serde_json::{Value, json};

use crate::components::sharing_components::starting_a_helper;
use crate::logic::control_port::{answer, first_line, parameters};
#[cfg(feature = "desktop")]
use crate::logic::live_windows::{self, WindowTarget};
use crate::logic::network_host;
use crate::logic::network_server::RemotePage;
#[cfg(feature = "desktop")]
use crate::logic::screens::enumerate_monitors;
use crate::logic::settings::{Repository, Settings, SpeakerNextPosition, View, ViewOutput};
use crate::logic::states::{Division, RunningPresentation};
use crate::logic::{fixtures, timer};

/// How long a page is given to answer a script. One that takes longer is
/// reported as not answering, which is a finding and not a reason to wait.
const PAGE_PATIENCE: Duration = Duration::from_secs(3);

/// How long the program is given to carry out a command.
const PROGRAM_PATIENCE: Duration = Duration::from_secs(30);

struct Request {
    path: String,
    parameters: HashMap<String, String>,
    answer: mpsc::Sender<Result<String, String>>,
}

/// What has been asked and not yet carried out. There is only something here
/// in a program started by [`run`].
static REQUESTS: Mutex<Option<mpsc::Receiver<Request>>> = Mutex::new(None);

#[cfg(feature = "desktop")]
fn fail(why: &str) -> ! {
    eprintln!("the stress test cannot start: {why}");
    std::process::exit(2)
}

/// Starts the program with settings of the test's own and does not return.
#[cfg(feature = "desktop")]
pub fn run(arguments: &[String]) -> ! {
    let [folder, control_port, stream_port, screens @ ..] = arguments else {
        fail("it needs a folder, a control port and a stream port");
    };
    let (Ok(control_port), Ok(stream_port)) = (control_port.parse(), stream_port.parse()) else {
        fail("a port is a number");
    };
    let folder = Path::new(folder);
    let library = folder.join("library");
    if !library.is_dir() {
        fail("there is no library/ in the folder");
    }

    crate::logic::window_platform::prepare();
    // Before anything reads them, and before there is a second thread. Without
    // this the run would write over the settings of whoever started it.
    unsafe {
        for name in [
            "HOME",
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
            "XDG_DATA_HOME",
            crate::logic::settings::TEST_FOLDER,
        ] {
            std::env::set_var(name, folder);
        }
        // Each run has its own, as it has on the others.
        #[cfg(target_os = "windows")]
        std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", folder.join("webview"));
    }
    settings(&library, stream_port, screens).save();
    if let Err(why) = open_the_port(control_port) {
        fail(&why);
    }

    dioxus::LaunchBuilder::new()
        .with_cfg(
            dioxus::desktop::Config::new()
                .with_custom_head(crate::logic::window_edits::HEAD.to_string())
                .with_window(tao::window::WindowBuilder::new().with_title("Cantara — stress"))
                .with_menu(None),
        )
        .launch(crate::App);
    std::process::exit(0)
}

/// Begins a run in the app on a phone if the test has left its note there:
/// `stress.txt` beside the settings, with the control and the stream port.
#[cfg(not(feature = "desktop"))]
pub fn begin_on_a_phone() {
    let Some(folder) = crate::logic::settings::get_settings_folder() else {
        return;
    };
    let Ok(note) = std::fs::read_to_string(folder.join("stress.txt")) else {
        return;
    };
    let ports: Vec<u16> = note
        .split_whitespace()
        .filter_map(|port| port.parse().ok())
        .collect();
    let [control_port, stream_port] = ports[..] else {
        log::error!("the note of the stress test has no two ports in it");
        return;
    };
    settings(&folder.join("library"), stream_port, &[]).save();
    match open_the_port(control_port) {
        Ok(()) => log::info!("the stress test operates Cantara"),
        Err(why) => log::error!("{why}"),
    }
}

/// Listens for the test, on a thread of its own.
fn open_the_port(port: u16) -> Result<(), String> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|error| format!("the control port is taken: {error}"))?;
    let (ask, asked) = mpsc::channel();
    if let Ok(mut requests) = REQUESTS.lock() {
        *requests = Some(asked);
    }
    std::thread::spawn(move || listen(&listener, &ask));
    Ok(())
}

/// Two projections and a console, each in a window of its own, and two
/// addresses in the network: one shows the slide, the other a stage monitor
/// whose clock has it drawn anew every second.
///
/// A phone has the console in its one window, and no projection.
fn settings(library: &Path, stream_port: u16, screens: &[String]) -> Settings {
    let mut settings = Settings::load();
    settings.wizard_completed = true;
    settings.show_presenter_console = true;
    settings.presenter_console_in_main_window = false;
    settings.stream.port = stream_port;
    settings.repositories = vec![Repository::new_local_folder(
        "Stress".to_string(),
        library.to_string_lossy().into_owned(),
    )];

    let mut stage = fixtures::speaker_design(SpeakerNextPosition::Right);
    if let crate::logic::settings::PresentationDesignSettings::Monitor(design) =
        &mut stage.presentation_design_settings
    {
        design.widgets = fixtures::both_widgets();
    }
    settings.presentation_designs.push(stage);
    let stage = settings.presentation_designs.len() - 1;

    let view = |which, name: &str, design_index, output| View {
        id: fixtures::view_id(which),
        name: name.to_string(),
        design_index,
        slide_settings_index: None,
        output,
        enabled: true,
        focus: Default::default(),
        unknown: Default::default(),
    };
    // Unless it says otherwise, the names the X server of the test gives its
    // outputs. The number is where it is expected among all the screens.
    let screen = |number: usize, usual: &str| ViewOutput::Screen {
        monitor_name: Some(format!(
            "{}#{number}",
            screens.get(number - 1).map_or(usual, String::as_str)
        )),
    };
    let network = |path: &str| ViewOutput::Network {
        path: path.to_string(),
    };
    settings.views = vec![
        view(1, "Beamer", None, screen(1, "DUMMY1")),
        view(2, "Balcony", None, screen(2, "DUMMY2")),
        view(3, "Phones", None, network("/")),
        view(4, "Stage", Some(stage), network("/stage")),
    ];
    settings.reference_view_index = 0;
    settings
}

/// Takes one request after the other and waits for the program to answer it.
fn listen(listener: &TcpListener, ask: &mpsc::Sender<Request>) {
    for mut stream in listener.incoming().flatten() {
        let Some(line) = first_line(&stream) else {
            continue;
        };
        let target = line.split_whitespace().nth(1).unwrap_or("/");
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let (tell, told) = mpsc::channel();
        let request = Request {
            path: path.to_string(),
            parameters: parameters(query),
            answer: tell,
        };
        let outcome = match ask.send(request) {
            Ok(()) => told
                .recv_timeout(PROGRAM_PATIENCE)
                .unwrap_or_else(|_| Err("the program does not answer".to_string())),
            Err(_) => Err("the program has stopped listening".to_string()),
        };
        match outcome {
            Ok(said) => answer(&mut stream, 200, &said),
            Err(why) => answer(&mut stream, 400, &why),
        }
    }
}

/// Carries out what the control port is asked, in the program's own tree.
/// Called by [`App`](crate::App); without [`run`] it does nothing.
pub fn use_control(settings: Signal<Settings>, running: Signal<Vec<RunningPresentation>>) {
    let generation = crate::logic::contexts::use_stream_generation();
    use_future(move || async move {
        let requests = REQUESTS.lock().ok().and_then(|mut held| held.take());
        let Some(requests) = requests else {
            return;
        };
        loop {
            // Polled: what is waited for comes from another thread.
            let Ok(request) = requests.try_recv() else {
                timer::sleep(Duration::from_millis(10)).await;
                continue;
            };
            let outcome = carry_out(&request, settings, running, generation).await;
            let _ = request.answer.send(outcome);
        }
    });
}

async fn carry_out(
    request: &Request,
    settings: Signal<Settings>,
    running: Signal<Vec<RunningPresentation>>,
    mut generation: Signal<u64>,
) -> Result<String, String> {
    match request.path.as_str() {
        "/state" => Ok(state(settings, running).await.to_string()),
        // Takes every song of the library into the running order, once.
        "/select" => pressed(
            in_page(
                &window(),
                r#"(() => {
                    const items = [...document.querySelectorAll(".selection_item")];
                    if (!items.length) return false;
                    if (!window.__selected) items.forEach((item) => item.click());
                    window.__selected = true;
                    return true;
                })()"#,
            )
            .await,
        ),
        "/start" => pressed(
            in_page(
                &window(),
                r#"(() => {
                    const start = document.querySelector("button.primary.smaller-buttons");
                    if (!start || start.disabled) return false;
                    start.click();
                    return true;
                })()"#,
            )
            .await,
        ),

        // The console's own controls, in the console's own window.
        "/console" => {
            #[cfg(feature = "desktop")]
            let console = live_windows::handles()
                .into_iter()
                .find(|(target, ..)| *target == WindowTarget::PresenterConsole)
                .map(|(.., window)| window)
                .ok_or("no console is open")?;
            #[cfg(not(feature = "desktop"))]
            let console = window();
            pressed(in_page(&console, &press(&request.parameters)?).await)
        }

        // "Apply now" of the screen map: the same two calls.
        #[cfg(feature = "desktop")]
        "/apply-screens" => {
            let monitors = enumerate_monitors(&window());
            let wanted = live_windows::wanted_screens(&settings.peek(), &monitors);
            live_windows::move_to(&monitors, &wanted);
            Ok("moved".to_string())
        }

        // The switches of the sharing panel.
        "/share-on" => {
            let stream = settings.peek().stream.clone();
            let views = settings.peek().served_views();
            starting_a_helper(move || {
                network_host::enable_viewer(stream.port, stream.password, views)?;
                network_host::enable_page(RemotePage::Console, stream.port, stream.remote_password)
            })
            .await?;
            generation += 1;
            Ok("shared".to_string())
        }
        "/share-off" => {
            network_host::disable_viewer();
            network_host::disable_page(RemotePage::Console);
            generation += 1;
            Ok("not shared".to_string())
        }
        other => Err(format!("no such control: {other}")),
    }
}

/// The script that works one control of the console's bar.
fn press(parameters: &HashMap<String, String>) -> Result<String, String> {
    let control = parameters.get("press").map(String::as_str).unwrap_or("");
    let work = match control {
        "previous" => "counter.previousElementSibling.click();".to_string(),
        "next" => "counter.nextElementSibling.click();".to_string(),
        "black" => "chapters.nextElementSibling.click();".to_string(),
        "chapter" => {
            let chapter: usize = parameters
                .get("chapter")
                .and_then(|chapter| chapter.parse().ok())
                .ok_or("which chapter?")?;
            format!(
                r#"chapters.value = "{chapter}";
                   chapters.dispatchEvent(new Event("change", {{ bubbles: true }}));"#
            )
        }
        "end" => r#"document.querySelector(".presenter-console").dispatchEvent(
                        new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));"#
            .to_string(),
        other => return Err(format!("the console has no {other}")),
    };
    Ok(format!(
        r#"(() => {{
            const counter = document.querySelector(".presenter-controls .slide-counter");
            const chapters = document.querySelector(".presenter-controls .chapter-select");
            if (!counter || !chapters) return false;
            {work}
            return true;
        }})()"#
    ))
}

fn pressed(answer: Option<Value>) -> Result<String, String> {
    match answer {
        Some(Value::Bool(true)) => Ok("done".to_string()),
        Some(_) => Err("that is not there to be pressed".to_string()),
        None => Err("the window does not answer".to_string()),
    }
}

/// What `script` comes to in the page of `window`, or `None` if the page does
/// not say in time.
async fn in_page(window: &DesktopContext, script: &str) -> Option<Value> {
    let (tell, told) = mpsc::channel();
    window
        .webview
        .evaluate_script_with_callback(script, move |said| {
            let _ = tell.send(said);
        })
        .ok()?;
    let asked = std::time::Instant::now();
    while asked.elapsed() < PAGE_PATIENCE {
        if let Ok(said) = told.try_recv() {
            return serde_json::from_str(&said).ok();
        }
        timer::sleep(Duration::from_millis(5)).await;
    }
    None
}

/// What a console shows, or `null` where there is none.
const CONSOLE: &str = r#"(() => document.querySelector(".presenter-console") && ({
    counter: document.querySelector(".slide-counter")?.textContent.trim() ?? null,
    black: !!document.querySelector(".chapter-select + button.contrast"),
}))()"#;

/// What a projection shows. The cover over the slide is `BLACK_SCREEN_STYLE`
/// in `presentation_components::renderer`.
#[cfg(feature = "desktop")]
const VIEW: &str = r#"(() => ({
    text: document.body.innerText,
    black: [...document.querySelectorAll("div")].some((cover) =>
        cover.style.zIndex === "1000" && cover.style.backgroundColor === "black"),
}))()"#;

/// How things stand: what the program holds, what each of its windows shows
/// and where it is, which screens there are, and what is being shared.
async fn state(settings: Signal<Settings>, running: Signal<Vec<RunningPresentation>>) -> Value {
    let presentation = running.peek().first().map(|running| {
        json!({
            "slide": running.position.as_ref().map(|position| position.slide_total()),
            "chapter": running.chapter_index(),
            "counter": running.counter_in(Division::Projection),
            "black": running.is_black_screen,
        })
    });
    let (monitors, pending, windows) = surfaces(settings).await;
    json!({
        "presentation": presentation,
        "windows": windows,
        "monitors": monitors,
        "pending": pending,
        "sharing": network_host::is_viewer_enabled()
            && network_host::is_page_enabled(RemotePage::Console),
        "consoles": network_host::connected(),
    })
}

/// How large a window is, without its frame.
///
/// On a Mac the page is asked. What the window says there is the size it was
/// opened with: tao asks a view that wry has put its own in place of.
#[cfg(feature = "desktop")]
async fn size_of(window: &DesktopContext) -> (u64, u64) {
    #[cfg(target_os = "macos")]
    {
        const DRAWN: &str =
            "[innerWidth, innerHeight].map((edge) => Math.round(edge * devicePixelRatio))";
        let drawn = in_page(window, DRAWN).await;
        let edge = |at: usize| {
            drawn
                .as_ref()
                .and_then(|size| size[at].as_u64())
                .unwrap_or(0)
        };
        (edge(0), edge(1))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let size = window.inner_size();
        (size.width.into(), size.height.into())
    }
}

/// The screens, how many windows are to be moved, and the windows.
#[cfg(feature = "desktop")]
async fn surfaces(settings: Signal<Settings>) -> (Value, usize, Vec<Value>) {
    let monitors = enumerate_monitors(&window());
    let wanted = live_windows::wanted_screens(&settings.peek(), &monitors);
    let pending = live_windows::pending(&live_windows::open_windows(), &wanted).len();

    let mut windows = Vec::new();
    for (target, on, window) in live_windows::handles() {
        let (kind, script) = match target {
            WindowTarget::PresenterConsole => ("console", CONSOLE),
            _ => ("view", VIEW),
        };
        let shows = in_page(&window, script).await;
        let position = window.outer_position().unwrap_or_default();
        let (width, height) = size_of(&window).await;
        windows.push(json!({
            "kind": kind,
            "on": on,
            "place": [position.x, position.y, width, height],
            "shows": shows,
        }));
    }
    (json!(monitors), pending, windows)
}

/// The one window of a phone, which is a console while there is something to
/// control. One that does not answer is taken for a console that does not.
#[cfg(not(feature = "desktop"))]
async fn surfaces(_settings: Signal<Settings>) -> (Value, usize, Vec<Value>) {
    let shows = in_page(&window(), CONSOLE).await;
    let windows = if shows == Some(Value::Null) {
        Vec::new()
    } else {
        vec![json!({ "kind": "console", "on": "the phone", "shows": shows })]
    };
    (json!([]), 0, windows)
}
