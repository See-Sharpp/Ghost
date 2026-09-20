use connectivity::yggdrasil::YggEvent;
use ratatui::DefaultTerminal;
use std::string::String;
use std::sync::mpsc;
use std::time::{Duration, Instant};

mod connectivity;
mod ui;

fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    let runtime = tokio::runtime::Runtime::new()?;
    ratatui::run(|terminal| app(terminal, &runtime))?;
    Ok(())
}

fn view_for(ygg: &YggEvent) -> (String, String) {
    match ygg {
        YggEvent::Checking => ("Checking for Yggdrasil...".into(), String::new()),
        YggEvent::Running => ("Yggdrasil active".into(), "[ Enter ] Continue".into()),
        YggEvent::NotFound => ("Yggdrasil not found, fetching...".into(), String::new()),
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

fn app(terminal: &mut DefaultTerminal, runtime: &tokio::runtime::Runtime) -> std::io::Result<()> {
    let mut radio_on = true;
    let mut last_blink = Instant::now();
    let mut home_screen = ui::home::HomeScreen::new();

    let mut glitch_frame: u8 = 0;
    let mut last_glitch = Instant::now();
    let (tx, rx) = mpsc::channel::<YggEvent>();

    let mut ygg = YggEvent::Checking;
    let mut nudge_until: Option<Instant> = None;
    let mut _success_since: Option<Instant> = None;
    let mut on_main_page = false;

    // Clear any pending input events from cargo run
    while crossterm::event::poll(Duration::from_millis(10))? {
        let _ = crossterm::event::read();
    }

    {
        let tx = tx.clone();
        runtime.spawn(async move {
            connectivity::yggdrasil::check_yggdrasil(&tx).await;
        });
    }

    loop {
        while let Ok(event) = rx.try_recv() {
            if let YggEvent::Success = event {
                _success_since = Some(Instant::now());
            }
            ygg = event;
        }

        // if let (YggEvent::Success, Some(since)) = (&ygg, success_since) {
        //     if since.elapsed() > Duration::from_millis(1000) {
        //         on_main_page = true;
        //     }
        // }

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
            if on_main_page {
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

        // radio blink
        if last_blink.elapsed() >= Duration::from_millis(500) {
            radio_on = !radio_on;
            last_blink = Instant::now();
        }

        //glitch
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
                            } else {
                                home_screen.activate_current();
                            }
                        }
                        _ => {}
                    }
                } else {
                    if key_event.code == crossterm::event::KeyCode::Enter {
                        match ygg {
                            YggEvent::Running => on_main_page = true,
                            YggEvent::Failed(_) => {
                                // Same internet-check block, copied again here
                                // (not shared as a function) for the retry path.
                                if connectivity::internet_connection::has_internet() {
                                    ygg = YggEvent::Checking;
                                    let tx = tx.clone();
                                    runtime.spawn(async move {
                                        connectivity::yggdrasil::check_yggdrasil(&tx).await;
                                    });
                                } else {
                                    ygg = YggEvent::Failed(String::from(
                                        "Internet connection not found!",
                                    ));
                                }
                            }
                            YggEvent::Checking
                            | YggEvent::NotFound
                            | YggEvent::Downloading { .. }
                            | YggEvent::Installing => {
                                nudge_until = Some(Instant::now() + Duration::from_millis(800));
                            }
                            YggEvent::Success => on_main_page = true, // ignored — auto-advances on its own
                        }
                    }
                }
            }
        }
    }
}
