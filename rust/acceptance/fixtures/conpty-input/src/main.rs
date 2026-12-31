use std::io::{self, Write};
use std::time::{Duration, Instant};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};

fn main() -> io::Result<()> {
    enable_raw_mode()?;
    let result = (|| -> io::Result<()> {
        println!("PROBE_READY");
        io::stdout().flush()?;
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut entries = Vec::new();
        while Instant::now() < deadline && entries.len() < 32 {
            if !event::poll(Duration::from_millis(100))? { continue; }
            if let Event::Key(key) = event::read()? {
                let code = match key.code { KeyCode::F(8) => "f8", KeyCode::Char('R') => "upper-r",
                    KeyCode::Char('r') => "lower-r", KeyCode::Esc => "escape", _ => "other" };
                let kind = match key.kind { KeyEventKind::Press => "press", KeyEventKind::Repeat => "repeat",
                    KeyEventKind::Release => "release" };
                let shifted = if key.modifiers.contains(KeyModifiers::SHIFT) { "shift" } else { "plain" };
                entries.push(format!("{code}:{kind}:{shifted}"));
                if code == "escape" && kind == "press" { break; }
            }
        }
        println!("PROBE_EVENTS:{}", entries.join(","));
        io::stdout().flush()
    })();
    disable_raw_mode()?;
    result
}
