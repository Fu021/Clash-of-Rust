//! Drafts and addresses of the LAN sharing settings.
use super::*;
use std::{net::IpAddr, time::Instant};

const ADDRESS_REFRESH: std::time::Duration = std::time::Duration::from_secs(3);
const CONSENT_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

pub(super) struct Draft {
    pub(super) editor: bool,
    pub(super) port: String,
    pub(super) username: String,
    pub(super) password: String,
    pub(super) addresses: Vec<IpAddr>,
    checked: Option<Instant>,
}

impl Draft {
    pub(super) fn new(settings: &Settings) -> Self {
        Self {
            editor: false,
            port: settings.lan_port.to_string(),
            username: settings.lan_username.clone(),
            password: settings.lan_password.clone(),
            addresses: Vec::new(),
            checked: None,
        }
    }

    /// Follow saved values in fields that the user has not edited.
    pub(super) fn refresh(&mut self, old: &Settings, new: &Settings) {
        if self.port.trim().parse() == Ok(old.lan_port) {
            self.port = new.lan_port.to_string();
        }
        if self.username == old.lan_username {
            self.username.clone_from(&new.lan_username);
        }
        if self.password == old.lan_password {
            self.password.clone_from(&new.lan_password);
        }
    }

    /// Collapsing the settings must not leave hidden edits behind.
    pub(super) fn discard(&mut self, settings: &Settings) {
        self.port = settings.lan_port.to_string();
        self.username.clone_from(&settings.lan_username);
        self.password.clone_from(&settings.lan_password);
    }

    pub(super) fn dirty(&self, settings: &Settings) -> bool {
        settings.lan_details_changed(&self.port, &self.username, &self.password)
    }
}

impl App {
    /// Follow Wi-Fi and hotspot changes while the settings page is visible.
    pub(super) fn lan_tick(&mut self) -> Task<Message> {
        if self.page != Page::Settings
            || !self.visible
            || self.exiting
            || self
                .lan
                .checked
                .is_some_and(|checked| checked.elapsed() < ADDRESS_REFRESH)
        {
            return Task::none();
        }
        self.lan.checked = Some(Instant::now());
        Task::perform(
            async {
                tokio::task::spawn_blocking(platform::lan_addresses)
                    .await
                    .unwrap_or_default()
            },
            Message::LanAddresses,
        )
    }

    /// Turning the password off needs the same deliberate consent as the
    /// Claude protection dialog.
    pub(super) fn set_lan_auth(&mut self, required: bool) -> Task<Message> {
        if required {
            return self.dispatch(Action::LanAuth(true));
        }
        if self.working || self.exiting || self.settings.claude_protection.is_some() {
            return Task::none();
        }
        let language = self.presentation_language;
        let task = self.ask(
            messages::lan_password_off_title(language),
            clash_client_core::messages::lan_password_off_detail(language).into(),
            messages::lan_password_off_confirm(language),
            desktop_view::Pending::LanWithoutPassword,
        );
        self.confirmation.as_mut().unwrap().ready_at = Some(Instant::now() + CONSENT_WAIT);
        task
    }

    pub(super) fn save_lan(&mut self) -> Task<Message> {
        let Draft {
            port,
            username,
            password,
            ..
        } = &self.lan;
        match self.settings.with_lan_details(port, username, password) {
            Ok(_) => {
                let action = Action::SaveLan(port.clone(), username.clone(), password.clone());
                self.dispatch(action)
            }
            Err(error) => {
                self.show_notice(format!("{error:#}"), true);
                Task::none()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::initial_state(Err(anyhow::anyhow!("isolated desktop test")), None)
    }

    #[test]
    fn turning_the_password_off_requires_three_seconds_of_consent() {
        let mut app = app();
        app.settings.set_lan_sharing(true);
        let _ = app.update(Message::LanAuth(false));
        assert_eq!(app.confirmation.as_ref().unwrap().wait(), 3);
        let _ = app.update(Message::Confirm);
        assert!(app.confirmation.is_some());
        let _ = app.update(Message::CancelConfirm);
        assert!(app.queued_actions.is_empty() && !app.working);
        let _ = app.update(Message::LanAuth(false));
        assert_eq!(app.confirmation.as_ref().unwrap().wait(), 3);
        app.confirmation.as_mut().unwrap().ready_at = Some(Instant::now());
        let _ = app.update(Message::Confirm);
        assert!(app.confirmation.is_none());
        let _ = app.update(Message::LanAuth(true));
        assert!(app.confirmation.is_none());
    }

    #[test]
    fn saved_values_replace_only_fields_without_edits() {
        let mut old = Settings::default();
        old.set_lan_sharing(true);
        let mut draft = Draft::new(&old);
        assert!(!draft.dirty(&old));
        draft.password = "typed-secret".into();
        let mut new = old.clone();
        new.lan_port = 9000;
        new.lan_password = "changed-elsewhere".into();
        draft.refresh(&old, &new);
        assert_eq!((&*draft.port, &*draft.password), ("9000", "typed-secret"));
        assert!(draft.dirty(&new));
        draft.discard(&new);
        assert!(!draft.dirty(&new));
    }
}
