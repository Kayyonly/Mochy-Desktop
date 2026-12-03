// the desktop program; everything lives in the library so the android build can start the same app from android_main

// a release build on windows opens no console window behind the app
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    mochy_native::run();
}
