use super::{InventoryRequest, Vault, types::*};
#[cfg(unix)]
use std::{
    io::{self, BufRead, IsTerminal, Read, Write},
    path::PathBuf,
};
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    List,
    Add,
    Replace,
    Check,
    Disable,
    Enable,
    Remove,
}

impl Action {
    #[cfg(unix)]
    fn parse(value: &str) -> Result<Self> {
        match value {
            "list" => Ok(Self::List),
            "add" => Ok(Self::Add),
            "replace" => Ok(Self::Replace),
            "check" => Ok(Self::Check),
            "disable" => Ok(Self::Disable),
            "enable" => Ok(Self::Enable),
            "remove" => Ok(Self::Remove),
            _ => Err(Failure::InvalidInput),
        }
    }
}

trait Terminal {
    fn read(&mut self, prompt: &str) -> Result<String>;
    fn say(&mut self, message: &str) -> Result<()>;
    fn password(&mut self) -> Result<Zeroizing<Vec<u8>>>;
}

#[cfg(unix)]
struct Console<'a> {
    input: io::StdinLock<'a>,
    output: io::StdoutLock<'a>,
}

#[cfg(unix)]
impl Terminal for Console<'_> {
    fn read(&mut self, prompt: &str) -> Result<String> {
        write!(self.output, "{prompt}").map_err(|_| Failure::Unavailable)?;
        self.output.flush().map_err(|_| Failure::Unavailable)?;
        let mut line = String::new();
        let size = (&mut self.input)
            .take(4097)
            .read_line(&mut line)
            .map_err(|_| Failure::Unavailable)?;
        if size == 0 {
            return Err(Failure::Cancelled);
        }
        if size > 4096 || !line.ends_with('\n') {
            return Err(Failure::InvalidInput);
        }
        line.pop();
        if line.ends_with('\r') {
            line.pop();
        }
        Ok(line)
    }

    fn say(&mut self, message: &str) -> Result<()> {
        writeln!(self.output, "{message}").map_err(|_| Failure::Unavailable)
    }

    fn password(&mut self) -> Result<Zeroizing<Vec<u8>>> {
        let value =
            provider_connections::vault::prompt_terminal_portal_password().map_err(|failure| {
                match failure {
                    provider_connections::Failure::Unsupported => Failure::Unsupported,
                    _ => Failure::Unavailable,
                }
            })?;
        validate_secret(value.as_bytes())?;
        Ok(Zeroizing::new(value.as_bytes().to_vec()))
    }
}

#[cfg(unix)]
pub fn run(profile: PathBuf, command: &str) -> Result<()> {
    let action = Action::parse(command)?;
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() || !io::stderr().is_terminal() {
        return Err(Failure::Unsupported);
    }
    let vault = Vault::new(profile)?;
    execute(
        &vault,
        &mut Console {
            input: io::stdin().lock(),
            output: io::stdout().lock(),
        },
        action,
    )
}

#[cfg(unix)]
pub fn failure_message(failure: Failure) -> &'static str {
    match failure {
        Failure::InvalidInput => {
            "Invalid command or entry. Use kareero-cli portal-passwords <list|add|replace|check|disable|enable|remove>."
        }
        Failure::Unsupported => "Portal password management requires an interactive terminal.",
        Failure::Conflict => "That portal account already exists or its registration needs review.",
        Failure::StaleRevision | Failure::NotFound => "The saved account changed. Select it again.",
        Failure::Uncertain => "The change could not be confirmed. Use check for that account.",
        _ => "The local portal password manager is unavailable.",
    }
}

fn describe(identity: &Identity) -> String {
    match &identity.realm {
        Realm::Single => format!("{} · {}", identity.origin, identity.account),
        Realm::Tenant { key } => format!(
            "{} · tenant {} · {}",
            identity.origin, key, identity.account
        ),
    }
}

fn select(
    vault: &Vault,
    terminal: &mut impl Terminal,
    choosing: bool,
) -> Result<Option<Credential>> {
    let search = terminal.read("Search by site, tenant or account (Enter for all): ")?;
    let mut previous = Vec::new();
    let mut cursor = None;
    loop {
        let page = vault.inventory(InventoryRequest {
            search: search.clone(),
            cursor: cursor.clone(),
            page_size: None,
        })?;
        if page.entries.is_empty() {
            terminal.say("No portal accounts match this page.")?;
        }
        for (index, row) in page.entries.iter().enumerate() {
            terminal.say(&format!(
                "{}. {}{}",
                index + 1,
                describe(&row.identity),
                if row.enabled { "" } else { " (disabled)" }
            ))?;
        }
        if page.next_cursor.is_some() {
            terminal.say("n  Next page")?;
        }
        if !previous.is_empty() {
            terminal.say("p  Previous page")?;
        }
        if !choosing && page.next_cursor.is_none() && previous.is_empty() {
            return Ok(None);
        }
        let choice = terminal.read(if choosing {
            "Select a number, n, p or q: "
        } else {
            "Enter n, p or q: "
        })?;
        match choice.trim() {
            "" | "q" => return Ok(None),
            "n" if page.next_cursor.is_some() => {
                previous.push(cursor);
                cursor = page.next_cursor;
            }
            "p" if !previous.is_empty() => cursor = previous.pop().ok_or(Failure::InvalidInput)?,
            number if choosing => {
                if let Some(selected) = number
                    .parse::<usize>()
                    .ok()
                    .and_then(|index| index.checked_sub(1))
                    .and_then(|index| page.entries.get(index))
                {
                    return Ok(Some(selected.clone()));
                }
                terminal.say("Select an account number shown on this page.")?;
            }
            _ => terminal.say("Choose an available page or q.")?,
        }
    }
}

fn read_identity(terminal: &mut impl Terminal) -> Result<Identity> {
    let origin = terminal.read("Portal HTTPS origin: ")?;
    let tenant = terminal.read("Tenant key (Enter for a single-tenant portal): ")?;
    let realm = if tenant.is_empty() {
        Realm::Single
    } else {
        Realm::Tenant { key: tenant }
    };
    Identity {
        origin,
        realm,
        account: terminal.read("Exact account: ")?,
    }
    .canonical()
}

fn status(row: Option<Credential>) -> &'static str {
    match row {
        None => "The local entry is absent.",
        Some(row) if row.write_pending => "The password change is unresolved. Use check again.",
        Some(row) => match row.local_status {
            LocalStatus::Present => "Password available in the system credential store.",
            LocalStatus::Missing => "Password absent from the system credential store.",
            LocalStatus::Unavailable => "The system credential store is unavailable.",
            LocalStatus::CleanupPending => "Local cleanup needs another check.",
            LocalStatus::Unchecked => "The local entry has not been checked.",
        },
    }
}

fn execute(vault: &Vault, terminal: &mut impl Terminal, action: Action) -> Result<()> {
    if action == Action::Add {
        let identity = read_identity(terminal)?;
        terminal.say(&describe(&identity))?;
        let row = vault.new_entry(
            identity,
            &fresh(),
            Policy::uniform(Decision::Manual),
            None,
            |_| terminal.password(),
        )?;
        return terminal.say(status(Some(row)));
    }

    let selected = select(vault, terminal, action != Action::List)?;
    let Some(row) = selected else { return Ok(()) };
    let id = &row.credential_ref;
    let revision = row.credential_revision;
    terminal.say(&describe(&row.identity))?;
    let message = match action {
        Action::Replace => status(Some(
            vault.replace(id, revision, &fresh(), |_| terminal.password())?,
        )),
        Action::Check => status(vault.check(id, revision)?),
        Action::Disable | Action::Enable => {
            let enabled = action == Action::Enable;
            vault.update(id, revision, &fresh(), |entry| entry.enabled = enabled)?;
            if enabled {
                "Local sign-in enabled."
            } else {
                "Local sign-in disabled."
            }
        }
        Action::Remove => {
            if terminal.read("Remove this sign-in from this device? Type yes to confirm: ")?
                != "yes"
            {
                return Err(Failure::Cancelled);
            }
            match vault.remove(id, revision, &fresh())? {
                Some(_) => "Local sign-in fenced. Cleanup needs a check.",
                None => "Local sign-in removed.",
            }
        }
        Action::List | Action::Add => return Err(Failure::InvalidInput),
    };
    terminal.say(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portal_credentials::{entry_secret, tests::OwnedRun};
    use std::collections::VecDeque;

    struct TestTerminal {
        answers: VecDeque<String>,
        output: String,
        canary: Zeroizing<Vec<u8>>,
        password_prompts: usize,
    }

    impl TestTerminal {
        fn new() -> Self {
            Self {
                answers: VecDeque::new(),
                output: String::new(),
                canary: generate().unwrap(),
                password_prompts: 0,
            }
        }

        fn answers(&mut self, values: &[&str]) {
            assert!(self.answers.is_empty());
            self.answers
                .extend(values.iter().map(|value| (*value).to_owned()));
        }
    }

    impl Terminal for TestTerminal {
        fn read(&mut self, _prompt: &str) -> Result<String> {
            self.answers.pop_front().ok_or(Failure::Cancelled)
        }

        fn say(&mut self, message: &str) -> Result<()> {
            self.output.push_str(message);
            self.output.push('\n');
            Ok(())
        }

        fn password(&mut self) -> Result<Zeroizing<Vec<u8>>> {
            self.password_prompts += 1;
            Ok(Zeroizing::new(self.canary.to_vec()))
        }
    }

    #[test]
    #[ignore = "writes only synthetic entries to the run-specific real OS credential store"]
    fn manual_terminal_flow_selects_an_exact_account_and_keeps_input_hidden() {
        let run = OwnedRun::new();
        let vault = run.vault();
        let mut ui = TestTerminal::new();
        let canary = Zeroizing::new(ui.canary.to_vec());
        ui.answers(&["HTTPS://CAREERS.EXAMPLE.TEST:443/", "", "Candidate"]);
        execute(&vault, &mut ui, Action::Add).unwrap();
        let row = vault
            .inventory(InventoryRequest::default())
            .unwrap()
            .entries
            .remove(0);
        let id = row.credential_ref;
        let old = run.entry(&id).slot.unwrap();
        assert_eq!(
            run.entry(&id).identity.origin,
            "https://careers.example.test"
        );
        ui.answers(&["candidate"]);
        execute(&vault, &mut ui, Action::List).unwrap();
        ui.answers(&["Candidate", "1"]);
        execute(&vault, &mut ui, Action::Check).unwrap();
        ui.answers(&["", "1"]);
        execute(&vault, &mut ui, Action::Disable).unwrap();
        assert!(!run.entry(&id).enabled);
        ui.answers(&["", "1"]);
        execute(&vault, &mut ui, Action::Enable).unwrap();
        ui.canary = generate().unwrap();
        ui.answers(&["", "1"]);
        execute(&vault, &mut ui, Action::Replace).unwrap();
        let replaced = run.entry(&id).slot.unwrap();
        assert_ne!(old, replaced);
        assert!(entry_secret(&vault.keychain, &old).unwrap().is_none());
        ui.answers(&["", "1", "no"]);
        assert!(matches!(
            execute(&vault, &mut ui, Action::Remove),
            Err(Failure::Cancelled)
        ));
        assert!(entry_secret(&vault.keychain, &replaced).unwrap().is_some());
        ui.answers(&["", "1", "yes"]);
        execute(&vault, &mut ui, Action::Remove).unwrap();
        assert!(entry_secret(&vault.keychain, &replaced).unwrap().is_none());
        assert_eq!(ui.password_prompts, 2);
        for value in [&canary, &ui.canary] {
            assert!(
                !ui.output
                    .as_bytes()
                    .windows(value.len())
                    .any(|bytes| bytes == value.as_slice())
            );
        }
    }
}
