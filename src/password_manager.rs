use cosmic::{
    Element, Task, Theme, cosmic_theme,
    iced::{Alignment, Length, Padding},
    style,
    widget::{self, settings::Section},
};

use crate::connections::credentials::Error;
use crate::{Message, fl, icon_cache_get};

/// A question to the keyring.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Query {
    List,
    /// Password to insert into the terminal.
    Paste(String),
    /// Password to show in the editor.
    Expand(String),
}

#[derive(Clone, Debug)]
pub enum Answer {
    List(Vec<String>),
    Secret(secstr::SecUtf8),
}

/// A change to the keyring; it is finished even if the page closes.
#[derive(Clone, Debug)]
pub enum Change {
    Save {
        /// Name before the change; `None` for a new entry.
        old: Option<String>,
        identifier: String,
        password: secstr::SecUtf8,
    },
    Delete(String),
}

#[derive(Clone, Debug)]
pub enum PasswordManagerMessage {
    Ask(Query),
    Answered(u64, Query, Result<Answer, Error>),
    /// Stops waiting for the keyring; a late answer is thrown away.
    CancelQuery,
    /// Asks the question that failed again.
    Retry,
    Collapse,
    /// Asks before deleting; `None` takes the question back.
    AskDelete(Option<String>),
    Delete(String),
    Changed(Change, Result<(), Error>),
    New,
    ToggleShowPassword,
    DescriptionInput(String),
    DescriptionInputAndUpdate(String),
    PasswordInput(String),
    PasswordInputAndUpdate(String),
    Update,
}

struct PasswordInputState {
    pub original: Option<InputState>,
    pub input: InputState,
    pub show_password: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct InputState {
    pub identifier: String,
    pub password: String,
}

/// The terminal a password goes to: the one in use when the page was opened.
/// The id changes with each connection attempt, so a tab that reconnected is
/// another destination.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Destination {
    pub pane: widget::pane_grid::Pane,
    pub entity: widget::segmented_button::Entity,
    pub terminal: u64,
}

struct Problem {
    text: String,
    /// Nothing went wrong: the user cancelled.
    cancelled: bool,
    retry: Option<Query>,
}

#[derive(Default)]
pub struct PasswordManager {
    input_state: Option<PasswordInputState>,
    password_list: Vec<String>,
    /// The list was read; an empty one means there are no passwords.
    listed: bool,
    pub destination: Option<Destination>,
    expanded_entry: Option<String>,
    /// Entry whose deletion waits for a confirmation.
    deleting: Option<String>,
    /// Numbers questions; never reused, so late answers are recognized.
    last_query: u64,
    waiting: Option<(u64, Query)>,
    saving: bool,
    problem: Option<Problem>,
}

impl PasswordManager {
    pub fn update(&mut self, msg: PasswordManagerMessage) -> Task<cosmic::Action<Message>> {
        match msg {
            PasswordManagerMessage::Ask(query) => return self.ask(query),
            PasswordManagerMessage::Answered(id, query, result) => {
                if !self.take_answer(id) {
                    return Task::none();
                }
                match result {
                    Ok(Answer::List(list)) => {
                        self.password_list = list;
                        self.listed = true;
                    }
                    Ok(Answer::Secret(password)) => {
                        // Pasting is the application's part.
                        if let Query::Expand(identifier) = query {
                            let input = InputState {
                                identifier: identifier.clone(),
                                password: password.into_unsecure(),
                            };
                            self.input_state = Some(PasswordInputState {
                                original: Some(input.clone()),
                                input,
                                show_password: false,
                            });
                            self.expanded_entry = Some(identifier);
                        }
                    }
                    Err(Error::Cancelled) => self.cancelled(Some(query)),
                    Err(error) => self.fail(error.to_string(), Some(query)),
                }
            }
            PasswordManagerMessage::CancelQuery => {
                if let Some((_, query)) = self.waiting.take() {
                    self.cancelled(Some(query));
                }
            }
            PasswordManagerMessage::Retry => {
                if let Some(query) = self.problem.take().and_then(|p| p.retry) {
                    return self.ask(query);
                }
            }
            PasswordManagerMessage::AskDelete(identifier) => {
                if identifier.as_deref() == Some("") {
                    // Never saved.
                    self.collapse();
                } else {
                    self.deleting = identifier;
                }
            }
            PasswordManagerMessage::Delete(identifier) => {
                self.deleting = None;
                return change(Change::Delete(identifier));
            }
            PasswordManagerMessage::Changed(change, result) => {
                return self.changed(change, result);
            }
            PasswordManagerMessage::Collapse => self.collapse(),
            PasswordManagerMessage::ToggleShowPassword => {
                if let Some(input_state) = self.input_state.as_mut() {
                    input_state.show_password = !input_state.show_password;
                }
            }
            PasswordManagerMessage::DescriptionInput(description) => {
                if let Some(input_state) = self.input_state.as_mut() {
                    input_state.input.identifier = description;
                }
            }
            PasswordManagerMessage::DescriptionInputAndUpdate(description) => {
                if let Some(input_state) = self.input_state.as_mut() {
                    input_state.input.identifier = description;
                    return self.save();
                }
            }
            PasswordManagerMessage::PasswordInput(password) => {
                if let Some(input_state) = self.input_state.as_mut() {
                    input_state.input.password = password;
                }
            }
            PasswordManagerMessage::PasswordInputAndUpdate(password) => {
                if let Some(input_state) = self.input_state.as_mut() {
                    input_state.input.password = password;
                    return self.save();
                }
            }
            PasswordManagerMessage::Update => return self.save(),
            PasswordManagerMessage::New => self.new_password(),
        }
        Task::none()
    }

    /// Forgets everything shown; answers still to come are thrown away.
    pub fn clear(&mut self) {
        *self = Self {
            last_query: self.last_query,
            ..Self::default()
        };
    }

    /// Whether this answers the current question, which ends with it.
    pub fn take_answer(&mut self, id: u64) -> bool {
        let current = self.waiting.as_ref().is_some_and(|(n, _)| *n == id);
        if current {
            self.waiting = None;
        }
        current
    }

    pub fn fail(&mut self, text: String, retry: Option<Query>) {
        self.problem = Some(Problem {
            text,
            cancelled: false,
            retry,
        });
    }

    pub fn cancelled(&mut self, retry: Option<Query>) {
        self.problem = Some(Problem {
            text: Error::Cancelled.to_string(),
            cancelled: true,
            retry,
        });
    }

    pub fn ask(&mut self, query: Query) -> Task<cosmic::Action<Message>> {
        self.last_query += 1;
        let id = self.last_query;
        self.waiting = Some((id, query.clone()));
        self.problem = None;
        cosmic::task::future(async move {
            let result = match &query {
                Query::List => store::fetch_password_list().await.map(Answer::List),
                Query::Paste(identifier) | Query::Expand(identifier) => {
                    store::get_password(identifier).await.map(Answer::Secret)
                }
            };
            Message::PasswordManager(PasswordManagerMessage::Answered(id, query, result))
        })
    }

    fn collapse(&mut self) {
        self.expanded_entry = None;
        self.input_state = None;
        self.password_list.retain(|name| !name.is_empty());
    }

    fn changed(
        &mut self,
        change: Change,
        result: Result<(), Error>,
    ) -> Task<cosmic::Action<Message>> {
        if matches!(change, Change::Save { .. }) {
            self.saving = false;
        }
        if let Err(error) = result {
            self.fail(error.to_string(), None);
            return Task::none();
        }
        match change {
            Change::Delete(identifier) => {
                self.password_list.retain(|name| *name != identifier);
                if self.expanded_entry.as_ref() == Some(&identifier) {
                    self.collapse();
                }
            }
            Change::Save {
                old,
                identifier,
                password,
            } => {
                self.problem = None;
                let old = old.unwrap_or_default();
                match self.password_list.iter().position(|name| *name == old) {
                    Some(i) => self.password_list[i] = identifier.clone(),
                    None if !self.password_list.contains(&identifier) => {
                        self.password_list.push(identifier.clone());
                    }
                    None => {}
                }
                if self.expanded_entry.as_ref() == Some(&old)
                    && let Some(state) = &mut self.input_state
                {
                    self.expanded_entry = Some(identifier.clone());
                    state.original = Some(InputState {
                        identifier,
                        password: password.into_unsecure(),
                    });
                    // Edited again while it was being saved.
                    return self.save();
                }
            }
        }
        Task::none()
    }

    fn save(&mut self) -> Task<cosmic::Action<Message>> {
        let Some(PasswordInputState {
            original, input, ..
        }) = &self.input_state
        else {
            return Task::none();
        };
        if self.saving
            || input.identifier.is_empty()
            || original.as_ref() == Some(input)
            // A new entry is saved once it has a password.
            || (original.is_none() && input.password.is_empty())
        {
            return Task::none();
        }
        self.saving = true;
        change(Change::Save {
            old: original.as_ref().map(|o| o.identifier.clone()),
            identifier: input.identifier.clone(),
            password: input.password.clone().into(),
        })
    }

    pub fn context_page(&self, theme: &Theme) -> Element<'_, Message> {
        let cosmic_theme::Spacing {
            space_s,
            space_xs,
            space_xxs,
            space_xxxs,
            ..
        } = theme.cosmic().spacing;

        let mut sections = Vec::with_capacity(3);
        let note = |text: String, color| {
            widget::text::body(text)
                .class(cosmic::theme::Text::Color(color))
                .width(Length::Fill)
        };
        let status = if self.waiting.is_some() {
            Some((
                note(fl!("keyring-waiting"), crate::design::secondary_text()),
                Some((fl!("cancel"), PasswordManagerMessage::CancelQuery)),
            ))
        } else {
            self.problem.as_ref().map(|problem| {
                (
                    note(
                        problem.text.clone(),
                        if problem.cancelled {
                            crate::design::secondary_text()
                        } else {
                            crate::design::error_text()
                        },
                    ),
                    problem
                        .retry
                        .is_some()
                        .then(|| (fl!("keyring-retry"), PasswordManagerMessage::Retry)),
                )
            })
        };
        if let Some((text, action)) = status {
            let mut row = widget::row::with_capacity(2)
                .push(text)
                .spacing(space_xs)
                .align_y(Alignment::Center);
            if let Some((label, message)) = action {
                row = row.push(
                    widget::button::standard(label).on_press(Message::PasswordManager(message)),
                );
            }
            sections.push(row.into());
        } else if self.listed && self.password_list.is_empty() {
            sections.push(
                widget::column::with_capacity(2)
                    .push(widget::text::body(fl!("passwords-empty")))
                    .push(
                        widget::text::caption(fl!("passwords-empty-description"))
                            .class(cosmic::theme::Text::Color(crate::design::secondary_text())),
                    )
                    .spacing(space_xxxs)
                    .into(),
            );
        }

        let mut passwords_section = widget::settings::section();

        for password_id in &self.password_list {
            let expanded = self.expanded_entry.as_ref() == Some(password_id);

            if self.deleting.as_ref() == Some(password_id) {
                passwords_section = passwords_section.add(
                    widget::row::with_children(vec![
                        widget::text::body(fl!("password-delete-ask", name = password_id.as_str()))
                            .width(Length::Fill)
                            .into(),
                        widget::button::standard(fl!("cancel"))
                            .on_press(Message::PasswordManager(PasswordManagerMessage::AskDelete(
                                None,
                            )))
                            .into(),
                        widget::button::destructive(fl!("sessions-delete"))
                            .on_press(Message::PasswordManager(PasswordManagerMessage::Delete(
                                password_id.clone(),
                            )))
                            .into(),
                    ])
                    .align_y(Alignment::Center)
                    .spacing(space_xxs),
                );
                continue;
            }

            passwords_section = passwords_section.add(
                widget::settings::item::item_row(vec![
                    widget::button::text(password_id.clone())
                        .on_press(Message::PasswordManager(PasswordManagerMessage::Ask(
                            Query::Paste(password_id.clone()),
                        )))
                        .into(),
                    widget::space::horizontal().into(),
                    crate::named(
                        widget::button::custom(icon_cache_get("edit-delete-symbolic", 16))
                            .on_press(Message::PasswordManager(PasswordManagerMessage::AskDelete(
                                Some(password_id.clone()),
                            )))
                            .class(style::Button::Icon),
                        fl!("password-delete"),
                    ),
                    crate::named(
                        if expanded {
                            widget::button::custom(icon_cache_get("go-up-symbolic", 16)).on_press(
                                Message::PasswordManager(PasswordManagerMessage::Collapse),
                            )
                        } else {
                            widget::button::custom(icon_cache_get("go-down-symbolic", 16)).on_press(
                                Message::PasswordManager(PasswordManagerMessage::Ask(
                                    Query::Expand(password_id.clone()),
                                )),
                            )
                        }
                        .class(style::Button::Icon),
                        crate::expand_label(expanded),
                    ),
                ])
                .align_y(Alignment::Center)
                .spacing(space_xxs),
            );

            if expanded && let Some(input_state) = &self.input_state {
                let expanded_section: Section<'_, Message> = widget::settings::section().add(
                    widget::column::with_children(vec![
                        widget::column::with_children(vec![
                            widget::text(fl!("password-input-description")).into(),
                            widget::text_input("", input_state.input.identifier.clone())
                                .on_input(move |text| {
                                    Message::PasswordManager(
                                        PasswordManagerMessage::DescriptionInput(text),
                                    )
                                })
                                .on_submit(move |text| {
                                    Message::PasswordManager(
                                        PasswordManagerMessage::DescriptionInputAndUpdate(text),
                                    )
                                })
                                .on_unfocus(Message::PasswordManager(
                                    PasswordManagerMessage::Update,
                                ))
                                .into(),
                        ])
                        .spacing(space_xxxs)
                        .into(),
                        widget::column::with_children(vec![
                            widget::text(fl!("password-input")).into(),
                            widget::secure_input(
                                "",
                                input_state.input.password.clone(),
                                Some(Message::PasswordManager(
                                    PasswordManagerMessage::ToggleShowPassword,
                                )),
                                !input_state.show_password,
                            )
                            .on_input(move |text| {
                                Message::PasswordManager(PasswordManagerMessage::PasswordInput(
                                    text,
                                ))
                            })
                            .on_submit(move |text| {
                                Message::PasswordManager(
                                    PasswordManagerMessage::PasswordInputAndUpdate(text),
                                )
                            })
                            .on_unfocus(Message::PasswordManager(PasswordManagerMessage::Update))
                            .into(),
                        ])
                        .spacing(space_xxxs)
                        .into(),
                    ])
                    .padding([0, space_s])
                    .spacing(space_xs),
                );

                let padding = Padding {
                    top: 0.0,
                    bottom: 0.0,
                    left: space_s.into(),
                    right: space_s.into(),
                };

                passwords_section =
                    passwords_section.add(widget::container(expanded_section).padding(padding))
            }
        }
        if !self.password_list.is_empty() {
            sections.push(passwords_section.into());
        }

        // Without the list there is no telling what is already there.
        if self.listed {
            let add_password = widget::row::with_children(vec![
                widget::space::horizontal().into(),
                widget::button::standard(fl!("add-password"))
                    .on_press(Message::PasswordManager(PasswordManagerMessage::New))
                    .into(),
            ]);
            sections.push(add_password.into());
        }

        widget::settings::view_column(sections).into()
    }

    pub fn new_password(&mut self) {
        if !self.password_list.contains(&"".to_string()) {
            self.password_list.push("".to_string());
        }
        self.input_state = Some(PasswordInputState {
            original: None,
            input: InputState {
                identifier: Default::default(),
                password: Default::default(),
            },
            show_password: false,
        });
        self.expanded_entry = Some("".to_string());
    }
}

/// Applies a change off the interface.
fn change(change: Change) -> Task<cosmic::Action<Message>> {
    cosmic::task::future(async move {
        let result = match &change {
            Change::Save {
                old,
                identifier,
                password,
            } => store::save_password(old.as_deref(), identifier, password).await,
            Change::Delete(identifier) => store::delete_password(identifier).await,
        };
        Message::PasswordManager(PasswordManagerMessage::Changed(change, result))
    })
}

mod store {
    use super::Error;
    use crate::connections::credentials::{connect, unlocked};
    use crate::identity::{APP_ID, APP_NAME};
    use std::collections::HashMap;

    fn attributes(identifier: &str) -> HashMap<&str, &str> {
        HashMap::from([("application", APP_ID), ("identifier", identifier)])
    }

    pub async fn fetch_password_list() -> Result<Vec<String>, Error> {
        let ss = connect().await?;
        let collection = match unlocked(&ss).await {
            // Nothing was ever stored.
            Err(Error::NoCollection) => return Ok(Vec::new()),
            other => other?,
        };
        let items = collection
            .search_items(HashMap::from([("application", APP_ID)]))
            .await?;
        let mut list = Vec::with_capacity(items.len());
        for item in items {
            // Session passwords have no identifier; they are managed there.
            if let Some(identifier) = item.get_attributes().await?.remove("identifier") {
                list.push(identifier);
            }
        }
        list.sort();
        Ok(list)
    }

    /// Never replaces an entry other than `old`.
    pub async fn save_password(
        old: Option<&str>,
        identifier: &str,
        password: &secstr::SecUtf8,
    ) -> Result<(), Error> {
        let ss = connect().await?;
        let collection = unlocked(&ss).await?;
        if old != Some(identifier)
            && !collection
                .search_items(attributes(identifier))
                .await?
                .is_empty()
        {
            return Err(Error::Exists);
        }
        collection
            .create_item(
                &format!("{APP_NAME} - {identifier}"),
                attributes(identifier),
                password.unsecure().as_bytes(),
                true,
                "text/plain",
            )
            .await?;
        if let Some(old) = old.filter(|old| *old != identifier) {
            for item in collection.search_items(attributes(old)).await? {
                item.delete().await?;
            }
        }
        Ok(())
    }

    pub async fn get_password(identifier: &str) -> Result<secstr::SecUtf8, Error> {
        let ss = connect().await?;
        let collection = unlocked(&ss).await?;
        let items = collection.search_items(attributes(identifier)).await?;
        let item = items.first().ok_or(Error::NotFound)?;
        String::from_utf8(item.get_secret().await?)
            .map(Into::into)
            .map_err(|_| Error::NotFound)
    }

    pub async fn delete_password(identifier: &str) -> Result<(), Error> {
        let ss = connect().await?;
        let collection = unlocked(&ss).await?;
        let items = collection.search_items(attributes(identifier)).await?;
        items.first().ok_or(Error::NotFound)?.delete().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret(manager: &PasswordManager, query: Query) -> PasswordManagerMessage {
        PasswordManagerMessage::Answered(
            manager.last_query,
            query,
            Ok(Answer::Secret("fixture".into())),
        )
    }

    #[test]
    fn answers_after_cancelling_or_closing_are_thrown_away() {
        let mut manager = PasswordManager::default();
        let query = Query::Expand("db".into());
        let _ = manager.ask(query.clone());
        let late = secret(&manager, query.clone());
        let _ = manager.update(PasswordManagerMessage::CancelQuery);
        let _ = manager.update(late);
        assert!(manager.input_state.is_none());

        let _ = manager.ask(query.clone());
        let late = secret(&manager, query.clone());
        manager.clear();
        // Another question is open when the old answer arrives.
        let _ = manager.ask(query.clone());
        let _ = manager.update(late);
        assert!(manager.input_state.is_none());
        let current = secret(&manager, query);
        let _ = manager.update(current);
        assert!(manager.input_state.is_some());
    }

    #[test]
    fn a_failed_list_is_not_an_empty_list() {
        let mut manager = PasswordManager::default();
        let _ = manager.ask(Query::List);
        let _ = manager.update(PasswordManagerMessage::Answered(
            manager.last_query,
            Query::List,
            Err(Error::Unavailable),
        ));
        assert!(!manager.listed);
        assert!(manager.problem.as_ref().is_some_and(|p| p.retry.is_some()));
    }

    #[test]
    fn a_failed_rename_keeps_the_old_name() {
        let mut manager = PasswordManager {
            password_list: vec!["a".into(), "b".into()],
            expanded_entry: Some("a".into()),
            ..Default::default()
        };
        let save = |old: &str, new: &str| Change::Save {
            old: Some(old.into()),
            identifier: new.into(),
            password: "fixture".into(),
        };
        let _ = manager.changed(save("a", "b"), Err(Error::Exists));
        assert_eq!(manager.password_list, ["a", "b"]);
        let _ = manager.changed(save("a", "c"), Ok(()));
        assert_eq!(manager.password_list, ["c", "b"]);
    }
}
