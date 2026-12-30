#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Invocación elevada (UAC): hace solo la escritura de OpenXR y sale sin abrir ventana.
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if let Some(code) = streamer_tuner_lib::elevated::run_elevated_os(&args) {
        std::process::exit(code)
    }
    streamer_tuner_lib::run()
}
