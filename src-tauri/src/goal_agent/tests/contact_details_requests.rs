//! What the Agent sends to a model holds nothing of the saved contact details.
use super::*;
use crate::contact_details::marker;

#[test]
fn no_request_of_an_agent_turn_holds_the_contact_details() {
    let f = Fixture::new();
    f.vacancy(FIRST, "example/coast");
    marker::save(f.root());
    let (_, wire) = local_turn_response_in(&f, &[("stop", "I found nothing to add.")], None);
    assert!(!wire.is_empty());
    for request in &wire {
        marker::assert_absent(&request.to_string());
    }
}
