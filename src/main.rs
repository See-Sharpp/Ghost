use connectivity::yggdrasil_connection::yggdrasil::YggEvent;
use ratatui::DefaultTerminal;
use std::sync::mpsc;
use std::time::{Duration, Instant};

mod connectivity;
mod encryption;
mod ui;
mod utils;

fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    let runtime = tokio::runtime::Runtime::new()?;
    ratatui::run(|terminal| app(terminal, &runtime))?;
    runtime.shutdown_timeout(Duration::from_millis(300));
    Ok(())
}

fn view_for(ygg: &YggEvent) -> (String, String) {
    match ygg {
        YggEvent::Checking => ("Checking for Yggdrasil...".into(), String::new()),
        YggEvent::Running => ("Yggdrasil active".into(), "[ Enter ] Continue".into()),
        YggEvent::NotFound => (
            "Yggdrasil not found".into(),
            "[ Enter ] Download & install".into(),
        ),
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
    let mut on_nightfall_page = false;

    let mut glitch_frame: u8 = 0;
    let mut last_glitch = Instant::now();
    let (tx, rx) = mpsc::channel::<YggEvent>();

    let mut ygg = YggEvent::Checking;
    let mut nudge_until: Option<Instant> = None;
    let mut on_main_page = false;

    while crossterm::event::poll(Duration::from_millis(10))? {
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

        if last_blink.elapsed() >= Duration::from_millis(500) {
            radio_on = !radio_on;
            last_blink = Instant::now();
        }

        if glitch_frame == 0 {
            if last_glitch.elapsed() >= Duration::from_secs(3) {
                glitch_frame = 1;
                last_glitch = Instant::now();
            }
        } else if last_glitch.elapsed() >= Duration::from_millis(80) {
            glitch_frame += 1;
            last_glitch = Instant::now();

            if glitch_frame > 3 {
                glitch_frame = 0;
            }
        }

        if crossterm::event::poll(Duration::from_millis(50))? {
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
                        crossterm::event::KeyCode::Char('5') => home_screen.select_index(4),
                        crossterm::event::KeyCode::Enter => {
                            if home_screen.selected_label() == "EXIT NODE" {
                                break Ok(());
                            } else if home_screen.selected_label() == "NIGHTFALL" {
                                nightfall_screen.open(runtime);
                                on_nightfall_page = true;
                            } else {
                                home_screen.activate_current();
                            }
                        }
                        _ => {}
                    }
                } else if key_event.code == crossterm::event::KeyCode::Enter {
                    match ygg {
                        YggEvent::Running | YggEvent::Success => {
                            match utils::five_words::Store::open("com", "ghost", "ghost-tui") {
                                Ok(mut store) => home_screen.set_words(store.get_or_create()),
                                Err(e) => home_screen.message = format!("words unavailable: {e}"),
                            }
                            on_main_page = true;
                        }
                        YggEvent::NotFound | YggEvent::Failed(_) => {
                            ygg = YggEvent::Downloading {
                                downloaded: 0,
                                total: None,
                            };
                            spawn_install(runtime, &tx);
                        }

                        YggEvent::Checking
                        | YggEvent::Downloading { .. }
                        | YggEvent::Installing => {
                            nudge_until = Some(Instant::now() + Duration::from_millis(800));
                        }
                    }
                }
            }
        }
    }
}
