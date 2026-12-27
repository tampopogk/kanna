use notify::event::{AccessKind, AccessMode, EventKind};

pub fn changed(event: &notify::Event) -> bool {
    !matches!(event.kind, EventKind::Access(kind) if kind != AccessKind::Close(AccessMode::Write))
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{CreateKind, ModifyKind, RemoveKind};

    fn event(kind: EventKind) -> notify::Event {
        notify::Event::new(kind).add_path("/repo/a.rs".into())
    }

    #[test]
    fn opening_or_reading_a_file_is_no_change() {
        for kind in [AccessKind::Open(AccessMode::Any), AccessKind::Read, AccessKind::Close(AccessMode::Read), AccessKind::Close(AccessMode::Execute), AccessKind::Any] {
            assert!(!changed(&event(EventKind::Access(kind))), "{kind:?}");
        }
    }

    #[test]
    fn writing_making_or_removing_a_file_is_a_change() {
        for kind in [
            EventKind::Access(AccessKind::Close(AccessMode::Write)),
            EventKind::Modify(ModifyKind::Any),
            EventKind::Create(CreateKind::File),
            EventKind::Remove(RemoveKind::File),
            EventKind::Any,
            EventKind::Other,
        ] {
            assert!(changed(&event(kind)), "{kind:?}");
        }
    }
}
