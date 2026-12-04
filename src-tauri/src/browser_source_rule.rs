//! Shared closed identifier and text checks for Companion read frames.
use uuid::Uuid;

pub fn uuid4(id: Uuid) -> bool {
    id.get_version_num() == 4 && id.get_variant() == uuid::Variant::RFC4122
}

pub fn reader_text(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.encode_utf16().count() <= max
        && !value.chars().any(char::is_control)
}
