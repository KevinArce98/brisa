#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod access;
mod app;
#[cfg(test)]
mod bench;
mod blocks;
mod boxdraw;
mod config;
mod crash;
mod emulator;
mod form;
mod frame;
mod hints;
mod i18n;
mod images;
mod input;
#[cfg(not(target_os = "macos"))]
mod instance;
mod keymap;
mod kitty_graphics;
mod kitty_keyboard;
mod layout;
mod links;
#[cfg(target_os = "macos")]
mod macos;
mod menu;
#[cfg(target_os = "macos")]
mod menubar;
mod menus;
mod notify;
mod opener;
mod output_file;
mod palette;
mod pane;
mod paste;
mod popup;
#[cfg(all(unix, not(target_os = "macos")))]
mod portal;
#[cfg(all(test, windows))]
mod powershell_tests;
mod program_status;
mod progress;
mod quick;
mod render;
mod requests;
mod saved_screen;
mod scrollbar;
mod search;
mod secure;
mod session;
mod settings;
mod shell;
mod shell_stream;
#[cfg(all(test, unix))]
mod shell_tests;
mod sources;
mod tabbar;
mod terminal;
mod themes;
mod titlebar;
mod update;
mod window;

use winit::event_loop::EventLoop;

use crate::app::App;
use crate::config::Config;
use crate::terminal::UserEvent;

fn main() {
    crash::install();
    #[cfg(not(target_os = "macos"))]
    {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        if instance::forward(&arguments) {
            return;
        }
        if !instance::claim() {
            let mut claimed = false;
            for _ in 0..100 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if instance::forward(&arguments) {
                    return;
                }
                if instance::claim() {
                    claimed = true;
                    break;
                }
            }
            if !claimed {
                eprintln!("brisa: another Brisa is running but did not answer");
                std::process::exit(1);
            }
        }
    }
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(error) => {
            eprintln!("brisa: cannot start: {error}");
            crash::record(&format!("cannot start: {error}"));
            std::process::exit(1);
        }
    };
    #[cfg(target_os = "macos")]
    macos::install(event_loop.create_proxy());
    let mut app = App::new(Config::load(), event_loop.create_proxy());
    if let Err(error) = event_loop.run_app(&mut app) {
        eprintln!("brisa: {error}");
        crash::record(&error.to_string());
        std::process::exit(1);
    }
}
