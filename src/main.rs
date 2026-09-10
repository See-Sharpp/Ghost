use std::string::String;
use ratatui::{DefaultTerminal};
use std::time::{Duration,Instant};
use std::sync::mpsc;

mod ui;
mod connectivity;


fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    let runtime = tokio::runtime::Runtime::new()?;
    ratatui::run(|terminal| app(terminal,&runtime))?;
    Ok(())
}

fn app(terminal: &mut DefaultTerminal, runtime: &tokio::runtime::Runtime) -> std::io::Result<()> {

    let mut radio_on = true;
    let mut last_blink =Instant::now();

    let mut status = String::from("CONNECT TO NETWORK");

    let mut glitch_frame:u8 =0;
    let mut last_glitch = Instant::now();
    let (tx, rx) = mpsc::channel();
    
    // Clear any pending input events from cargo run
    while crossterm::event::poll(Duration::from_millis(10))? {
        let _ = crossterm::event::read();
    }
    
    loop {
        if let Ok(new_status) = rx.try_recv() {
            status = new_status;
        }
        terminal.draw(|frame|{
            ui::landing::render(frame, radio_on, glitch_frame, &status)
        })?;

        // radio blink
        if last_blink.elapsed()>= Duration::from_millis(500){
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
                if key_event.code == crossterm::event::KeyCode::Char('q') {
                    break Ok(());
                }
                if key_event.code == crossterm::event::KeyCode::Enter {
                    if connectivity::internet_connection::has_internet(){
                        status = String::from("Internet connection found!");
                        terminal.draw(|frame| {
                            ui::landing::render(frame, radio_on, glitch_frame, &status)
                        })?;

                        let tx = tx.clone();

                        runtime.spawn(async move {
                            connectivity::yggdrasil::check_yggdrasil(&tx).await;
                        });
                    }
                    else{
                        status = String::from("Internet connection not found!");
                        terminal.draw(|frame| {
                            ui::landing::render(frame, radio_on, glitch_frame, &status)
                        })?;
                    }
                }
            }
        }
    }
}
