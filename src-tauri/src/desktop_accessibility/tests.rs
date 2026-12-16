use super::{Disposition, linux};

#[cfg(target_os = "linux")]
#[test]
fn only_a_current_owner_can_dispatch_or_choose_web_fallback() {
    use std::cell::Cell;
    let sent = Cell::new(0);
    for (before, at_dispatch, supported, expected) in [
        (false, true, true, Disposition::Retired),
        (true, false, true, Disposition::Retired),
        (true, false, false, Disposition::Retired),
        (true, true, false, Disposition::Unsupported),
        (true, true, true, Disposition::Dispatched),
        (true, true, true, Disposition::Dispatched),
    ] {
        let current = Cell::new(before);
        let result = linux::deliver(
            || current.get(),
            || {
                assert!(before);
                current.set(at_dispatch);
                supported.then_some(|| sent.set(sent.get() + 1))
            },
        );
        assert_eq!(result, expected);
    }
    assert_eq!(sent.get(), 2);
}

#[cfg(target_os = "linux")]
#[test]
fn only_a_string_and_signed_politeness_form_the_supported_notification() {
    use gtk::glib::Type;
    let pair = [Type::STRING, Type::I32];
    assert!(linux::compatible(Type::UNIT, &pair));
    for args in [
        &[][..],
        &pair[..1],
        &[Type::STRING, Type::U32],
        &[Type::I32, Type::STRING],
        &[Type::STRING, Type::I32, Type::BOOL],
    ] {
        assert!(!linux::compatible(Type::UNIT, args));
    }
    assert!(!linux::compatible(Type::BOOL, &pair));
}
