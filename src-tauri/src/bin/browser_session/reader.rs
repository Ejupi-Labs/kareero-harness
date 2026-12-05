use super::{Frame, invalid, read_frame, write_frame};
use kareero_lib::browser_source_rule::reader_text as text;
pub(super) use kareero_lib::browser_source_rule::{
    Item, Link, Mode, ReadOutcome, RuleOption, Source, uuid4,
};
use serde::{Deserialize, Deserializer, de::Error};
use std::io::{self, Read, Write};
use uuid::Uuid;

pub(super) fn is_false(value: &bool) -> bool {
    !value
}

pub(super) fn requested_flag<'de, D: Deserializer<'de>>(input: D) -> Result<bool, D::Error> {
    if bool::deserialize(input)? {
        Ok(true)
    } else {
        Err(D::Error::custom("invalid reader request flag"))
    }
}

pub(super) fn requested_options<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<Option<Vec<RuleOption>>, D::Error> {
    Vec::deserialize(input).map(Some)
}

pub(super) fn checked(
    result: &Frame,
    session: Uuid,
    goal: Uuid,
    source: &Source,
    hello: &str,
    offer_rules: bool,
) -> io::Result<ReadOutcome> {
    let Frame::ReaderResult {
        version: 2,
        sequence: 1,
        session_id,
        goal_id,
        source_id,
        source_revision,
        url,
        mode,
        outcome,
        observed_at,
        items,
        links,
        rule_options,
    } = result
    else {
        return Err(invalid());
    };
    let mut address = source.address(url).ok_or_else(invalid)?;
    address.set_query(None);
    if *session_id != session
        || *goal_id != goal
        || *source_id != source.source_id
        || *source_revision != source.revision
        || *mode != source.mode
        || address.as_str() != hello
        || !observed_at.ends_with('Z')
        || time::OffsetDateTime::parse(observed_at, &time::format_description::well_known::Rfc3339)
            .is_err()
        || items.len() > 8
        || links.len() > 8
        || rule_options.is_some() != offer_rules
        || rule_options
            .as_ref()
            .is_some_and(|options| !source.valid_rule_options(url, options))
    {
        return Err(invalid());
    }
    let expected_items = match (mode, outcome) {
        (_, ReadOutcome::NeedsNavigation) => items.is_empty(),
        (Mode::Detail, ReadOutcome::Declared) => source.rule.is_some() && items.len() == 1,
        (Mode::Detail, ReadOutcome::SelectedPage) => items.len() == 1,
        (Mode::List, ReadOutcome::Declared) => source.rule.is_some() && !items.is_empty(),
        (Mode::List, ReadOutcome::SelectedPage) => false,
    };
    if !expected_items {
        return Err(invalid());
    }
    let mut urls = std::collections::BTreeSet::new();
    for item in items {
        if source.address(&item.url).is_none()
            || !urls.insert(&item.url)
            || ((source.mode == Mode::Detail) != (&item.url == url))
            || !text(&item.title, 200)
            || item.text.as_ref().is_some_and(|value| {
                !text(
                    value,
                    if source.mode == Mode::Detail {
                        1000
                    } else {
                        280
                    },
                )
            })
        {
            return Err(invalid());
        }
    }
    urls.clear();
    for link in links {
        if &link.url == url
            || source.address(&link.url).is_none()
            || !urls.insert(&link.url)
            || !text(&link.label, 150)
        {
            return Err(invalid());
        }
    }
    Ok(*outcome)
}

pub(super) fn command(session_id: Uuid, goal_id: Uuid) -> Frame {
    Frame::ReaderCommand {
        version: 2,
        session_id,
        goal_id,
        sequence: 1,
    }
}

pub(super) fn relay(
    attached: &Frame,
    hello: &str,
    pipe: &mut (impl Read + Write),
    browser: &mut impl Read,
    output: &mut impl Write,
) -> io::Result<()> {
    let Frame::ReaderAttached {
        version: 2,
        session_id,
        goal_id,
        source,
        offer_rules,
    } = attached
    else {
        return Err(invalid());
    };
    if !source.valid() || !source.initial(hello) || !uuid4(*session_id) || !uuid4(*goal_id) {
        return Err(invalid());
    }
    write_frame(&mut *output, attached)?;
    let Frame::ReaderCommand {
        version: 2,
        session_id: session,
        goal_id: goal,
        sequence: 1,
    } = read_frame(&mut *pipe)?
    else {
        return Err(invalid());
    };
    if session != *session_id || goal != *goal_id {
        return Err(invalid());
    }
    write_frame(output, &command(session, goal))?;
    let result = read_frame(browser)?;
    checked(&result, session, goal, source, hello, *offer_rules)?;
    write_frame(pipe, &result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Cursor;

    fn ids() -> (Uuid, Uuid, Uuid) {
        (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4())
    }

    fn configured(id: Uuid) -> Source {
        serde_json::from_value(json!({
            "sourceId":id, "revision":7, "origin":"https://workshop.example",
            "pathPrefix":"/jobs/", "queryRule":{"path":"/jobs/detail","key":"job"},
            "mode":"detail", "rule":{"root":"main.opening","title":"h1","text":"p.summary","link":null}
        })).unwrap()
    }

    const HELLO: &str = "https://workshop.example/jobs/detail";
    fn observed(session: Uuid, goal: Uuid, source_id: Uuid) -> Frame {
        serde_json::from_value(json!({
            "type":"reader_result","version":2,"sequence":1,"sessionId":session,
            "goalId":goal,"sourceId":source_id,"sourceRevision":7,"mode":"detail",
            "url":"https://workshop.example/jobs/detail?job=42","outcome":"declared",
            "observedAt":"2026-12-01T10:00:00.000Z",
            "items":[{"url":"https://workshop.example/jobs/detail?job=42","title":"Morning baker","text":"Part-time shifts in Porto."}],
            "links":[{"url":"https://workshop.example/jobs/detail?job=12","label":"See another opening"}]
        })).unwrap()
    }

    #[test]
    fn configured_reader_keeps_only_the_reviewed_goal_address_and_query() {
        let (session, goal, source_id) = ids();
        let source = configured(source_id);
        assert!(source.valid());
        assert!(source.initial(HELLO));
        let result = observed(session, goal, source_id);
        assert_eq!(
            checked(&result, session, goal, &source, HELLO, false).unwrap(),
            ReadOutcome::Declared
        );
        assert!(checked(&result, session, Uuid::new_v4(), &source, HELLO, false).is_err());
        assert!(
            checked(
                &result,
                session,
                goal,
                &source,
                "https://workshop.example/jobs/another",
                false
            )
            .is_err()
        );
        for unsafe_value in [
            "?job=042",
            "?job=42&token=secret",
            "?job=42&job=2",
            "?job=%34%32",
            "?token=42",
            "?job=42#session",
            "?",
            "#",
        ] {
            assert!(source.address(&(HELLO.to_owned() + unsafe_value)).is_none());
        }
        let mut result = observed(session, goal, source_id);
        if let Frame::ReaderResult { items, .. } = &mut result {
            items[0].url.push_str("&token=never");
        }
        assert!(checked(&result, session, goal, &source, HELLO, false).is_err());
    }

    struct Pipe {
        input: Cursor<Vec<u8>>,
        output: Vec<u8>,
    }
    impl Read for Pipe {
        fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
            self.input.read(data)
        }
    }
    impl Write for Pipe {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.output.write(data)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn relay_passes_exactly_one_bound_observation_and_refuses_a_foreign_one() {
        let (session, goal, source_id) = ids();
        let attached = Frame::ReaderAttached {
            version: 2,
            session_id: session,
            goal_id: goal,
            source: configured(source_id),
            offer_rules: false,
        };
        let mut commands = Vec::new();
        write_frame(&mut commands, &command(session, goal)).unwrap();
        for allowed in [true, false] {
            let result = observed(
                session,
                if allowed { goal } else { Uuid::new_v4() },
                source_id,
            );
            let mut input = Vec::new();
            write_frame(&mut input, &result).unwrap();
            let mut pipe = Pipe {
                input: Cursor::new(commands.clone()),
                output: Vec::new(),
            };
            let verdict = relay(
                &attached,
                HELLO,
                &mut pipe,
                &mut Cursor::new(&input),
                &mut Vec::new(),
            );
            assert_eq!(verdict.is_ok(), allowed);
            if allowed {
                assert_eq!(pipe.output, input);
            } else {
                assert!(pipe.output.is_empty());
            }
        }
    }

    #[test]
    fn a_witnessed_option_is_a_closed_choice_and_requires_the_explicit_probe_flag() {
        let (session, goal, source_id) = ids();
        let source = configured(source_id);
        let mut result = observed(session, goal, source_id);
        let options: Vec<RuleOption> = serde_json::from_value(json!([{
            "rule":{"root":"main.opening","title":"h1","text":"p.summary","link":null},
            "items":[{"url":"https://workshop.example/jobs/detail?job=42","title":"Morning baker"}]
        }]))
        .unwrap();
        let Frame::ReaderResult { rule_options, .. } = &mut result else {
            unreachable!()
        };
        *rule_options = Some(options.clone());
        assert!(checked(&result, session, goal, &source, HELLO, false).is_err());
        assert!(checked(&result, session, goal, &source, HELLO, true).is_ok());
        let exact = &options[0].rule;
        let page = "https://workshop.example/jobs/detail?job=42";
        assert_eq!(
            source.witnessed_rule(page, &options, exact).as_ref(),
            Some(exact)
        );
        let mut changed = exact.clone();
        changed.text = Some("p.about".into());
        assert_eq!(source.witnessed_rule(page, &options, &changed), None);
        let mut foreign = options;
        foreign[0].items[0].url = "https://elsewhere.example/jobs/detail?job=42".into();
        assert!(!source.valid_rule_options(page, &foreign));
    }
}
