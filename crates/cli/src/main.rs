use std::process::ExitCode;
use tk_protocol::{Move, PROTOCOL_VERSION};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [arg] if arg == "--version" => println!("thien-ky {}", env!("CARGO_PKG_VERSION")),
        [arg] if arg == "capabilities" => println!(
            "Thiên Kỳ | protocol={PROTOCOL_VERSION} | notation=true | rules=false | engine=false | ui=false"
        ),
        [arg, value] if arg == "parse-move" => match value.parse::<Move>() {
            Ok(m) => println!("{m} (syntax only)"),
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::from(2);
            }
        },
        _ => {
            eprintln!("usage: thien-ky [--version | capabilities | parse-move <coordinate>]");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
