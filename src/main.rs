use ferrum_jarvis::{
    context::Scenario,
    core::{Assistant, Decision},
    providers::Mock,
};
use std::io::{self, BufRead, Read, Write};
mod evolution;
mod gpu_local;
mod local;
mod personal;
mod session;
fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mut args = args.by_ref().peekable();
    if args.next_if(|s| s == "--evolution").is_some() {
        let personal = args.next_if(|s| s == "--personal").is_some();
        if args.next().is_some() {
            // --allow-fcc ends up here: the legacy online path is not part of this build.
            return Err(io::Error::other("--evolution [--personal]"));
        }
        return evolution::run(personal, false);
    }
    let interactive = args.next_if(|s| s == "--jarvis").is_some();
    let name = args.next().unwrap_or_else(|| "normal".into());
    let Some(s) = name
        .to_str()
        .and_then(Scenario::parse)
        .filter(|_| args.next().is_none())
    else {
        eprintln!("Nur Testszenarien: normal | heiss | fehlt | alt | ungueltig | unsicher | eco | signiert");
        std::process::exit(2)
    };
    if interactive {
        return session::run(s);
    }
    let bot = Assistant::new(Mock, s);
    let mut out = io::stdout().lock();
    writeln!(
        out,
        concat!(
            "FERRUM JARVIS · AI02 | MOCK-SIMULATION | Testbild: {} | ",
            "eingefrorene Testzeit | keine KI oder Live-Daten | Hilfe · /ende"
        ),
        name.to_string_lossy()
    )?;
    out.flush()?;
    let mut input = io::stdin().lock();
    let mut buf = Vec::with_capacity(515);
    loop {
        buf.clear();
        if (&mut input).take(515).read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        if buf.len() == 515 && !buf.ends_with(b"\n") {
            input.skip_until(b'\n')?;
        }
        if buf.ends_with(b"\n") {
            buf.pop();
            if buf.ends_with(b"\r") {
                buf.pop();
            }
        }
        let line = std::str::from_utf8(&buf).unwrap_or("");
        if line == "/ende" {
            break;
        }
        let r = bot.ask(line);
        let status = match r.decision {
            Decision::Answer => "Antwort",
            Decision::Denied => "Gesperrt",
            Decision::ProviderFailure => "Fehler",
        };
        writeln!(out, "[Mock · {status}] {}", r.text)?;
        out.flush()?;
    }
    Ok(())
}
