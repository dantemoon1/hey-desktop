#![deny(unsafe_code)]

mod agent;
mod app;
mod brand;
mod cache;
mod commands;
mod hey;
mod images;
// The login item is registered through ServiceManagement's Objective-C API.
#[allow(unsafe_code)]
mod login_item;
mod notify;
mod reading;
// The webview attaches to the native window, so its FFI lives in one module.
#[allow(unsafe_code)]
mod rich;
mod ui;
// Sparkle is dynamically loaded from the packaged macOS bundle.
#[allow(unsafe_code)]
mod updater;
mod watch;

pub use app::*;

fn setup(state: &mut State, waker: rune::Waker) {
    // Rune wakes the window when a picture finishes decoding, and asks for a frame
    // that would draw it. The view still has to run again to hand the decoded
    // picture to the body, so the waker rebuilds it too.
    let handle = state.handle.clone();
    let wake: rune::Waker = std::sync::Arc::new(move || {
        waker();
        let handle = handle.clone();
        handle.update(|state, _| state.image_epoch = state.image_epoch.wrapping_add(1));
    });
    state.images = Some(images::Images::new(wake));
}

fn main() {
    // The same binary is the background agent: no window, no app, just the feed.
    if agent::requested() {
        std::process::exit(agent::run());
    }

    let app = rune::App::new(rune::AppSpec::<State> {
        fonts: rune_theme_opencode::FONTS,
        families: rune_theme_opencode::FAMILIES,
        min_size: Some((900.0, 600.0)),
        on_key: Some(on_key),
        setup: Some(setup),
        ..rune::AppSpec::new(
            "HEY Desktop",
            (1180.0, 760.0),
            || unreachable!("state is initialized with the app handle"),
            ui::view,
        )
    });
    let handle = app.handle();
    let init_handle = handle.clone();

    app.init(move || State::new(init_handle))
        .on_ready(move |window| startup(handle.clone(), hey::HeyCli::discover(), window.clone()))
        // Quitting stops the watch and any in-flight sign-in, so neither child
        // outlives the app.
        .on_quit(|state: &mut State, _: &mut rune::Tx| {
            state
                .login_cancel
                .store(true, std::sync::atomic::Ordering::SeqCst);
            stop_watch(state);
        })
        .run();
}
