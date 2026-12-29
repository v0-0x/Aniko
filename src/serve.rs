//! Sabiko without a window: the page is all there is to see of it. For
//! computers without a screen, and inside the app for Android.

use std::env;
use std::ffi::OsString;
use std::io;
use std::sync::mpsc;
use std::thread;

use crate::backend::Backend;
use crate::desktop::{Instance, Program, Request};
use crate::paths;
use crate::server::Alone;
use crate::util::{Error, Result};

/// What Sabiko is started with for this.
pub const COMMAND: &str = "serve";

const USAGE: &str = "\
sabiko serve [--port NUMBER] [--lan] [--until-input-ends]

  --port              Where the page is, instead of what the settings say.
  --lan               Also for other devices at home.
  --until-input-ends  Ends with the program that started it.";

/// Has whoever knows this do everything, and other programs of this computer
/// nothing.
const KEY: &str = "SABIKO_KEY";

#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    port: Option<u16>,
    lan: bool,
    until_input_ends: bool,
}

impl Options {
    fn read(mut arguments: impl Iterator<Item = OsString>) -> Result<Self> {
        let mut options = Self::default();
        while let Some(argument) = arguments.next() {
            match argument.to_str() {
                Some("--lan") => options.lan = true,
                Some("--until-input-ends") => options.until_input_ends = true,
                Some("--port") => {
                    let port = arguments.next().and_then(|p| p.to_str()?.parse().ok());
                    options.port = Some(port.ok_or(Error::new(USAGE))?);
                }
                _ => return Err(Error::new(USAGE)),
            }
        }
        Ok(options)
    }
}

/// Serves until it's asked to end.
pub fn run(
    arguments: impl Iterator<Item = OsString>,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let program = Program::this()?;
    let arguments: Vec<_> = arguments.collect();
    let options = Options::read(arguments.iter().cloned())?;
    let dir = paths::data_dir();
    paths::create_private_dir(&dir)?;
    let Some(instance) = Instance::claim(&dir, None)? else {
        return Err("Sabiko runs already, with the same data.".into());
    };
    let backend = Backend::open()?;
    backend.server.stand_alone(Alone {
        port: options.port,
        lan: options.lan,
        key: env::var(KEY).ok().filter(|key| !key.is_empty()),
    });
    backend.server.follow(&backend);
    if let Some(trouble) = backend.server.trouble() {
        let hint = "If something else uses it, maybe another Sabiko, choose another with --port.";
        return Err(format!("{trouble}. {hint}").into());
    }
    backend.start();
    // The app for Android waits for this line before it trusts the port.
    let port = backend.server.port(&backend);
    println!("Sabiko's page: http://localhost:{port}");
    if options.until_input_ends {
        let ask = backend.asker();
        thread::spawn(move || {
            let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
            ask(Request::Quit);
        });
    }
    wait_for_end(&backend);
    backend.sharing.stop(&backend);
    backend.server.stop();
    backend.torrents.streamer.stop();
    backend.downloads.close();
    backend.saved.close();
    if backend.is_restarting() {
        // The next one is to be the one that runs.
        drop(instance);
        let again = [OsString::from(COMMAND)].into_iter().chain(arguments);
        let e = program.start_again(again);
        return Err(format!("Sabiko couldn't start again: {e}").into());
    }
    Ok(())
}

fn wait_for_end(backend: &Backend) {
    let (tell, told) = mpsc::channel();
    backend.requests().on_new(move || {
        // Only fails once nobody waits any more.
        let _ = tell.send(());
    });
    while backend.requests().take() != Some(Request::Quit) {
        if told.recv().is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_its_options() {
        let read = |given: &[&str]| Options::read(given.iter().map(OsString::from));
        assert_eq!(read(&[]).unwrap(), Options::default());
        let all = read(&["--port", "8080", "--until-input-ends", "--lan"]).unwrap();
        assert_eq!(
            all,
            Options {
                port: Some(8080),
                lan: true,
                until_input_ends: true,
            }
        );
        assert!(read(&["--port"]).is_err());
        assert!(read(&["--port", "70000"]).is_err());
        assert!(read(&["video.mkv"]).is_err());
    }
}
