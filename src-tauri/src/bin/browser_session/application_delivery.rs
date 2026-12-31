use super::{
    invalid,
    portal::{self, Attachment, Client},
    read_packet, write_packet,
};
use kareero_lib::reviewed_application::{
    self as delivery, Approval, Choice, Control, ControlKind, Disclosure, HostStop, HostedRoute,
    Placement, ProviderReceipt, ReviewedApplication, Selection, WitnessedForm,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io, path::Path};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Review { choices: Vec<Choice> },
    Place { approval: Approval },
    Submit { approval: Approval },
    Stop { approval: Approval },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Observed {
    outcome: String,
    witness: Uuid,
    form_digest: String,
    destination: String,
    controls: Vec<Control>,
}

/// What Chrome shows now. A command which gets no answer, a page which is no
/// longer the reviewed one and a session past its end are told apart.
fn observed(
    reply: io::Result<Value>,
    route: &HostedRoute,
    expiry_ms: i64,
) -> Result<Observed, HostStop> {
    let reply = reply.map_err(|_| {
        if portal::utc_ms() >= expiry_ms {
            HostStop::SessionEnded
        } else {
            HostStop::ChromeUnreached
        }
    })?;
    let reply: Observed = serde_json::from_value(reply).map_err(|_| HostStop::FormChanged)?;
    if reply.outcome != "observed" || reply.destination != route.destination {
        return Err(HostStop::FormChanged);
    }
    Ok(reply)
}

struct Live<'a> {
    route: &'a HostedRoute,
    route_wire: Value,
    expiry_ms: i64,
    witness: WitnessedForm,
}

impl Live<'_> {
    fn deadline(&self) -> i64 {
        (portal::utc_ms() + 28_000).min(self.expiry_ms)
    }

    fn check(&self, client: &mut Client<'_>) -> Result<WitnessedForm, HostStop> {
        if portal::utc_ms() >= self.expiry_ms {
            return Err(HostStop::SessionEnded);
        }
        let current = observed(
            client.command(
                json!({"kind":"form","route":self.route_wire,"command":{
                    "kind":"check_application","witness":self.witness.witness,
                    "formDigest":self.witness.form_digest
                }}),
                Uuid::new_v4(),
                self.deadline(),
            ),
            self.route,
            self.expiry_ms,
        )?;
        Ok(WitnessedForm {
            witness: current.witness,
            form_digest: current.form_digest,
            destination: current.destination,
            controls: current.controls,
            ..self.witness.clone()
        })
    }

    fn place(&self, client: &mut Client<'_>, placement: Placement<'_>) -> bool {
        match placement.disclosure {
            Disclosure::Answer {
                control_id, value, ..
            } => client
                .command(
                    json!({"kind":"form","route":self.route_wire,"command":{
                        "kind":"place","controlId":control_id,
                        "witness":self.witness.witness,"value":value
                    }}),
                    Uuid::new_v4(),
                    self.deadline(),
                )
                .is_ok_and(|reply| reply == json!({"outcome":"placement_attempted"})),
            Disclosure::Document { control_id, .. } => {
                let Some(bytes) = placement.bytes else {
                    return false;
                };
                let Some(file) = file_payload(placement.disclosure) else {
                    return false;
                };
                client
                    .upload_attachment(
                        Attachment {
                            route: &self.route_wire,
                            control_id,
                            witness: &self.witness.witness.to_string(),
                            file: &file,
                            bytes,
                        },
                        self.deadline(),
                    )
                    .is_ok()
            }
        }
    }

    fn activate(&self, client: &mut Client<'_>, disclosures: &[Disclosure]) -> io::Result<Value> {
        let submit = self
            .witness
            .controls
            .iter()
            .find(|control| control.kind == ControlKind::Activate)
            .ok_or_else(invalid)?;
        let approved: Vec<_> = self
            .witness
            .controls
            .iter()
            .filter(|control| control.kind != ControlKind::Activate)
            .map(|control| {
                let item = disclosures.iter().find(|item| match item {
                    Disclosure::Answer { control_id, .. }
                    | Disclosure::Document { control_id, .. } => *control_id == control.id,
                });
                match item {
                    Some(Disclosure::Answer { value, .. }) => {
                        json!({"controlId":control.id,"value":value})
                    }
                    Some(document @ Disclosure::Document { .. }) => {
                        json!({"controlId":control.id,"file":file_payload(document)})
                    }
                    None if control.kind == ControlKind::File => {
                        json!({"controlId":control.id,"file":null})
                    }
                    None => json!({"controlId":control.id,"value":""}),
                }
            })
            .collect();
        client.command(
            json!({"kind":"form","route":self.route_wire,"command":{
                "kind":"submit","controlId":submit.id,
                "witness":self.witness.witness,"approved":approved
            }}),
            Uuid::new_v4(),
            self.deadline(),
        )
    }
}

fn file_payload(disclosure: &Disclosure) -> Option<Value> {
    match disclosure {
        Disclosure::Document {
            filename,
            media_type,
            size,
            sha256,
            ..
        } => Some(json!({"name":filename,"mediaType":media_type,"size":size,"sha256":sha256})),
        Disclosure::Answer { .. } => None,
    }
}

fn provider_receipt(attempt_id: Uuid, value: Value) -> Option<ProviderReceipt> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Confirmation {
        outcome: String,
        evidence_kind: String,
        provider_reference: String,
    }
    let response: Confirmation = serde_json::from_value(value).ok()?;
    let provider_id = Uuid::parse_str(&response.provider_reference).ok()?;
    if response.outcome != "confirmed"
        || response.evidence_kind != "lever_application_redirect"
        || !response
            .provider_reference
            .eq_ignore_ascii_case(&provider_id.to_string())
    {
        return None;
    }
    Some(ProviderReceipt {
        attempt_id,
        provider_reference: response.provider_reference,
    })
}

/// Tell the desktop why before the session ends.
pub(super) fn refuse(
    output: &mut impl io::Write,
    refusal: impl Into<delivery::Error>,
) -> io::Result<()> {
    reply::<Value>(output, Err(refusal.into()))
}

fn reply<T: serde::Serialize>(
    output: &mut impl io::Write,
    result: Result<T, delivery::Error>,
) -> io::Result<()> {
    let frame = match result {
        Ok(value) => json!({"ok":true,"value":value}),
        Err(error) => json!({"ok":false,"error":error}),
    };
    write_packet(output, &frame)
}

pub(super) fn drive(
    root: &Path,
    selection: Selection,
    route: &HostedRoute,
    session_id: Uuid,
    expiry_ms: i64,
    client: &mut Client<'_>,
    desktop: (&mut impl io::Read, &mut impl io::Write),
) -> io::Result<()> {
    let (input, output) = desktop;
    let route_wire = serde_json::to_value(route)?;
    let inspection_sequence = client.next();
    let inspected = client.command(
        json!({"kind":"form","route":route_wire,"command":{"kind":"inspect_application"}}),
        Uuid::new_v4(),
        (portal::utc_ms() + 28_000).min(expiry_ms),
    );
    let form = match observed(inspected, route, expiry_ms) {
        Ok(form) => form,
        Err(stop) => return refuse(output, stop),
    };
    let live = Live {
        route,
        route_wire,
        expiry_ms,
        witness: WitnessedForm {
            session_id,
            grant_revision: 1,
            inspection_sequence,
            witness: form.witness,
            form_digest: form.form_digest,
            destination: form.destination,
            controls: form.controls,
            expires_at: expiry_ms / 1000,
        },
    };
    reply(
        output,
        Ok(json!({
            "sessionId":session_id,"destination":live.witness.destination,
            "controls":live.witness.controls,"expiresAt":live.witness.expires_at
        })),
    )?;
    let mut application = None;
    loop {
        let step = read_packet(&mut *input)?;
        match step {
            Step::Review { choices } => {
                let checked = match live.check(client) {
                    Ok(checked) => checked,
                    Err(stop) => return refuse(output, stop),
                };
                if checked != live.witness {
                    return refuse(output, HostStop::FormChanged);
                }
                match ReviewedApplication::review(root, selection.clone(), checked, choices) {
                    Ok(reviewed) => {
                        reply(output, reviewed.view(root))?;
                        application = Some(reviewed);
                    }
                    Err(error) => {
                        application = None;
                        reply::<Value>(output, Err(error))?;
                    }
                }
            }
            Step::Place { approval } => {
                let reviewed = application.as_ref().ok_or_else(invalid)?;
                let checked = match live.check(client) {
                    Ok(checked) => checked,
                    Err(stop) => return refuse(output, stop),
                };
                reply(
                    output,
                    reviewed.place(root, &checked, approval, |item| live.place(client, item)),
                )?;
            }
            Step::Submit { approval } => {
                let reviewed = application.as_ref().ok_or_else(invalid)?;
                let checked = match live.check(client) {
                    Ok(checked) => checked,
                    Err(stop) => return refuse(output, stop),
                };
                let result = reviewed.submit(root, &checked, approval, |attempt, disclosures| {
                    // Client correlates this reply to the exact session, action and sequence.
                    provider_receipt(attempt, live.activate(client, disclosures).ok()?)
                });
                return reply(output, result);
            }
            Step::Stop { approval } => {
                return reply(
                    output,
                    delivery::stop(root, selection.reference.goal_id, approval),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_provider_redirect_receipt_can_confirm_the_attempt() {
        let attempt = Uuid::new_v4();
        let reference = "1dddfe2f-1671-4d5b-bb79-010102020303";
        let confirmed = provider_receipt(
            attempt,
            json!({
                "outcome":"confirmed","evidenceKind":"lever_application_redirect",
                "providerReference":reference
            }),
        )
        .unwrap();
        assert_eq!(confirmed.attempt_id, attempt);
        assert_eq!(confirmed.provider_reference, reference);
        for reply in [
            json!({"outcome":"activation_attempted"}),
            json!({"outcome":"uncertain"}),
            json!({"outcome":"confirmed","evidenceKind":"activation_ack","providerReference":reference}),
            json!({"outcome":"confirmed","evidenceKind":"lever_application_redirect","providerReference":"short"}),
            json!({"outcome":"confirmed","evidenceKind":"lever_application_redirect","providerReference":reference,"url":"https://example.invalid"}),
        ] {
            assert!(provider_receipt(attempt, reply).is_none());
        }
    }
}
