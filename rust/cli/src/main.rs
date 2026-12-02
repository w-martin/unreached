use std::ffi::OsString;

fn main() {
    let args: Vec<OsString> = std::env::args_os().collect();
    let code = unreached_cli::run(&args, &mut unreached_cli::Context::from_process());
    std::process::exit(code);
}
