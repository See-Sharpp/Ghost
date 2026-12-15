use connectivity::yggdrasil_connection::yggdrasil::YggEvent;
use ratatui::DefaultTerminal;
use std::sync::mpsc;
use std::time::{Duration, Instant};

mod connectivity;
mod encryption;
mod identity;
mod peers;
mod ui;
mod utils;

const SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(300);
const INPUT_DRAIN_INTERVAL: Duration = Duration::from_millis(10);
const EVENT_POLL_INTERVAL: Duration = Duration::from_millis(50);
const BLINK_INTERVAL: Duration = Duration::from_millis(500);
const GLITCH_INTERVAL: Duration = Duration::from_secs(3);
const GLITCH_FRAME_INTERVAL: Duration = Duration::from_millis(80);
const GLITCH_FRAMES: u8 = 3;
const NUDGE_DURATION: Duration = Duration::from_millis(800);

fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    if connectivity::yggdrasil_connection::config::handle_setup_command()
        .map_err(|error| color_eyre::eyre::eyre!("{error:#}"))?
    {
        return Ok(());
    }
    let runtime = tokio::runtime::Runtime::new()?;
    ratatui::run(|terminal| app(terminal, &runtime))?;
    runtime.shutdown_timeout(SHUTDOWN_TIMEOUT);
    Ok(())
}

fn view_for(ygg: &YggEvent) -> (String, String) {
    match ygg {
        YggEvent::Checking => ("Checking for Network...".into(), String::new()),
        YggEvent::Running => ("Network active".into(), "[ Enter ] Continue".into()),
        YggEvent::NotFound => (
            "Yggdrasil not found".into(),
            "[ Enter ] Download & install".into(),
        ),
        YggEvent::NeedsPeers => (
            "Yggdrasil peer setup needs administrator permission".into(),
            "[ Enter ] Configure peers".into(),
        ),
        YggEvent::Configuring => ("Configuring Yggdrasil peers...".into(), String::new()),
        YggEvent::Downloading { downloaded, total } => {
            let text = match total {
                Some(t) if *t > 0 => format!(
                    "Downloading Yggdrasil... {} KB / {} KB",
                    downloaded / 1024,
                    t / 1024
                ),
                _ => format!("Downloading Yggdrasil... {} KB", downloaded / 1024),
            };
            (text, String::new())
        }
        YggEvent::Installing => {
            let text = if cfg!(target_os = "linux") {
                "Installing Yggdrasil...".to_string()
            } else {
                "Complete the installer window that just opened".to_string()
            };
            (text, String::new())
        }
        YggEvent::Success => (
            "Yggdrasil installed \u{2713}".into(),
            "[ Enter ] Continue".into(),
        ),
        YggEvent::Failed(e) => (format!("Error: {e}"), "[ Enter ] Retry".into()),
    }
}

fn spawn_install(runtime: &tokio::runtime::Runtime, tx: &mpsc::Sender<YggEvent>) {
    let tx = tx.clone();
    runtime.spawn(async move {
        connectivity::yggdrasil_connection::yggdrasil::install_yggdrasil(&tx).await;
    });
}

fn app(terminal: &mut DefaultTerminal, runtime: &tokio::runtime::Runtime) -> std::io::Result<()> {
    let mut radio_on = true;
    let mut last_blink = Instant::now();
    let mut home_screen = ui::home::HomeScreen::new();
    let mut nightfall_screen = ui::nightfall::NightfallScreen::new();
    let mut past_connections_screen = ui::past_connections::PastConnectionsScreen::new();
    let mut on_nightfall_page = false;
    let mut on_past_connections_page = false;

    let mut glitch_frame: u8 = 0;
    let mut last_glitch = Instant::now();
    let (tx, rx) = mpsc::channel::<YggEvent>();
    // Status messages from the background job that keeps our code online on the DHT.
    let (code_status_tx, code_status_rx) = mpsc::channel::<String>();
    let mut publisher_started = false;

    let mut ygg = YggEvent::Checking;
    let mut nudge_until: Option<Instant> = None;
    let mut on_main_page = false;

    while crossterm::event::poll(INPUT_DRAIN_INTERVAL)? {
        let _ = crossterm::event::read();
    }

    {
        let tx = tx.clone();
        runtime.spawn(async move {
            connectivity::yggdrasil_connection::yggdrasil::check_yggdrasil(&tx).await;
        });
    }

    loop {
        while let Ok(event) = rx.try_recv() {
            ygg = event;
        }
        while let Ok(status) = code_status_rx.try_recv() {
            home_screen.message = status;
        }
        if on_nightfall_page {
            nightfall_screen.poll();
            if nightfall_screen.take_redraw() {
                terminal.clear()?;
            }
        }
        if let Some(until) = nudge_until {
            if Instant::now() > until {
                nudge_until = None;
            }
        }

        let (status, hint) = if nudge_until.is_some() {
            ("Still working, hang tight...".to_string(), String::new())
        } else {
            view_for(&ygg)
        };

        terminal.draw(|frame| {
            if on_nightfall_page {
                ui::nightfall::render(frame, &nightfall_screen);
            } else if on_past_connections_page {
                ui::past_connections::render(frame, &mut past_connections_screen);
            } else if on_main_page {
                ui::home::draw_home(
                    frame,
                    frame.area(),
                    &mut home_screen,
                    radio_on,
                    glitch_frame,
                );
            } else {
                ui::landing::render(frame, radio_on, glitch_frame, &status, &hint);
            }
        })?;

        if last_blink.elapsed() >= BLINK_INTERVAL {
            radio_on = !radio_on;
            last_blink = Instant::now();
        }

        if glitch_frame == 0 {
            if last_glitch.elapsed() >= GLITCH_INTERVAL {
                glitch_frame = 1;
                last_glitch = Instant::now();
            }
        } else if last_glitch.elapsed() >= GLITCH_FRAME_INTERVAL {
            glitch_frame += 1;
            last_glitch = Instant::now();

            if glitch_frame > GLITCH_FRAMES {
                glitch_frame = 0;
            }
        }

        if crossterm::event::poll(EVENT_POLL_INTERVAL)? {
            if let crossterm::event::Event::Key(key_event) = crossterm::event::read()? {
                if key_event.kind == crossterm::event::KeyEventKind::Release {
                    continue;
                }
                if on_nightfall_page {
                    if key_event.code == crossterm::event::KeyCode::Esc {
                        nightfall_screen.close();
                        terminal.clear()?;
                        on_nightfall_page = false;
                    } else if let Some(request) = nightfall_screen.handle_key(key_event.code) {
                        nightfall_screen.start(request, runtime);
                    }
                    continue;
                }
                if on_past_connections_page {
                    if past_connections_screen.handle_key(key_event.code) {
                        on_past_connections_page = false;
                        terminal.clear()?;
                    }
                    continue;
                }
                if key_event.code == crossterm::event::KeyCode::Char('q') {
                    break Ok(());
                }
                if on_main_page {
                    match key_event.code {
                        crossterm::event::KeyCode::Down | crossterm::event::KeyCode::Char('j') => {
                            home_screen.select_next();
                        }
                        crossterm::event::KeyCode::Up | crossterm::event::KeyCode::Char('k') => {
                            home_screen.select_previous();
                        }
                        crossterm::event::KeyCode::Char('1') => home_screen.select_index(0),
                        crossterm::event::KeyCode::Char('2') => home_screen.select_index(1),
                        crossterm::event::KeyCode::Char('3') => home_screen.select_index(2),
                        crossterm::event::KeyCode::Char('4') => home_screen.select_index(3),
                        crossterm::event::KeyCode::Enter => {
                            if home_screen.selected_label() == ui::home::EXIT_MENU_LABEL {
                                break Ok(());
                            } else if home_screen.selected_label() == ui::home::NIGHTFALL_MENU_LABEL
                            {
                                nightfall_screen.open(runtime);
                                on_nightfall_page = true;
                            } else if home_screen.selected_label()
                                == ui::home::PAST_CONNECTIONS_MENU_LABEL
                            {
                                past_connections_screen.open();
                                on_past_connections_page = true;
                            } else {
                                home_screen.activate_current();
                            }
                        }
                        _ => {}
                    }
                } else if key_event.code == crossterm::event::KeyCode::Enter {
                    match ygg {
                        YggEvent::Running | YggEvent::Success => {
                            // Your real 5-word code: the fingerprint of your code key.
                            match identity::code::my_words() {
                                Ok(words) => home_screen.set_words(words),
                                Err(e) => home_screen.message = format!("code unavailable: {e}"),
                            }
                            // Put the code online (and keep it online) in the background.
                            if !publisher_started {
                                identity::discovery::start_publisher(code_status_tx.clone());
                                publisher_started = true;
                            }
                            on_main_page = true;
                        }
                        YggEvent::NotFound | YggEvent::NeedsPeers | YggEvent::Failed(_) => {
                            ygg = YggEvent::Checking;
                            spawn_install(runtime, &tx);
                        }

                        YggEvent::Checking
                        | YggEvent::Configuring
                        | YggEvent::Downloading { .. }
                        | YggEvent::Installing => {
                            nudge_until = Some(Instant::now() + NUDGE_DURATION);
                        }
                    }
                }
            }
        }
    }
}
