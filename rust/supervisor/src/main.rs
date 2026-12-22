use lasso_supervisor_experiment::{probe, Supervisor, DEADLINE};
use std::io::{self, BufRead, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn worker(stall: bool) -> io::Result<()> {
    // Binding before readiness gives this child actual listener ownership.
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let identity = format!(
        "worker-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    if !stall {
        println!("READY {} {identity}", listener.local_addr()?);
        io::stdout().flush()?;
    }
    let (sender, done) = mpsc::channel();
    thread::spawn(move || {
        // Parent death or explicit shutdown closes this private pipe.
        for line in io::stdin().lock().lines() {
            if line.is_err() {
                break;
            }
        }
        let _ = sender.send(());
    });
    loop {
        if done.try_recv().is_ok() {
            return Ok(());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                stream.set_write_timeout(Some(Duration::from_millis(200)))?;
                // An abandoned observer must not terminate the worker.
                let _ = writeln!(stream, "{identity}");
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(2))
            }
            Err(e) => return Err(e),
        }
    }
}

fn engine(generation: &str, stall: bool) -> io::Result<()> {
    let generation = generation
        .parse::<u64>()
        .map_err(|_| io::Error::other("invalid generation"))?;
    if !stall {
        println!("ENGINE {generation}");
        io::stdout().flush()?;
    }
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line == format!("{generation} PING") || line == format!("{generation} STOP") {
            println!("{line}");
        } else {
            println!("DENIED");
        }
        io::stdout().flush()?;
    }
    Ok(())
}

fn experiment() -> io::Result<()> {
    let executable = std::env::current_exe()?;
    let mut supervisor = Supervisor::start(&executable)?;
    let address = supervisor.address();
    let identity = format!("{}\n", supervisor.identity());
    for cycle in 0..10 {
        let generation = supervisor.generation();
        if cycle % 2 == 0 {
            supervisor.crash_engine()?;
        }
        supervisor.replace_engine()?;
        if supervisor.ping(generation).is_ok() {
            return Err(io::Error::other("stale generation accepted"));
        }
        if supervisor.ping(supervisor.generation())? != identity
            || probe(address, DEADLINE)? != identity
        {
            return Err(io::Error::other("worker identity changed"));
        }
    }
    println!(
        "VERIFIED host={} cycles=10 worker_pid={} identity={} address={address}",
        std::env::consts::OS,
        supervisor.worker_pid(),
        supervisor.identity()
    );
    supervisor.shutdown()?;
    if probe(address, Duration::from_millis(200)).is_ok() {
        return Err(io::Error::other("listener survived shutdown"));
    }
    println!("VERIFIED full_shutdown listener_closed");
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("worker") => worker(false),
        Some("worker-stall") => worker(true),
        Some("engine") | Some("engine-stall") => engine(
            args.get(2)
                .ok_or_else(|| io::Error::other("missing generation"))?,
            args[1] == "engine-stall",
        ),
        Some("experiment") => experiment(),
        Some("recover") if args.len() == 4 => lasso_supervisor_experiment::recovery::run(
            std::path::Path::new(&args[2]),
            std::path::Path::new(&args[3]),
        ),
        _ => Err(io::Error::other(
            "opt-in only: use experiment; worker/engine are disposable fixtures",
        )),
    }
}
