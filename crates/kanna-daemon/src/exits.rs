use crate::Event;
use kanna_detect::exits::Exits;
use std::sync::Arc;

pub fn watch(events: crate::runtime::Events) -> std::io::Result<Arc<Exits>> {
    let exits = Arc::new(Exits::new()?);
    let waiting = exits.clone();
    std::thread::Builder::new().name("kanna.exits".into()).spawn(move || loop {
        match waiting.wait(None) {
            Ok(pids) if pids.is_empty() => {}
            Ok(pids) => {
                if events.send(Event::Exited(pids)).is_err() {
                    return;
                }
            }
            Err(error) => {
                log!("kanna-daemon: stopped watching background work exit: {error}");
                return;
            }
        }
    })?;
    Ok(exits)
}
