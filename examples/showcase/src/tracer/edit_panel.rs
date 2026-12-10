//! Tracer edit panel wiring parse-preserving `TextField` + `EnumSelectField`
//! (backed by `gpui-component` `InputState` and `SelectState`) to the minimal
//! `MutationCoordinator` and `Replica<Users>`.

use gpui::{Context, IntoElement, ParentElement, Render, SharedString, Window, div};
use gpui_admin_core::mutation::{MutationCoordinator, MutationId, Settlement};
use gpui_admin_core::provider::{FilterValue, UpdatePatch};
use gpui_admin_core::replica::Replica;
use gpui_admin_ui::form::{
    EnumOption, EnumSelectBinding, EnumSelectField, FormSubmitError, SaveSubmission, TextField,
    TextFieldBinding,
};
use gpui_component::input::Input;
use gpui_component::select::Select;

use super::resource::{Users, apply_user_patch};
use super::schema::user::{User, UserField, UserStatus};

/// Headless form controller for editing a tracer [`User`] (`name` + `status`).
pub struct TracerUserEditForm {
    previous: User,
    name: TextField,
    status: EnumSelectField<UserStatus>,
    pending_mutation: Option<MutationId>,
}

impl TracerUserEditForm {
    /// Creates an edit form loaded from `user`.
    #[must_use]
    pub fn new(user: User) -> Self {
        let name = TextField::new(user.name.clone()).required().max_len(120);
        let options = UserStatus::ALL
            .iter()
            .copied()
            .map(|status| EnumOption::new(status, status.as_str()))
            .collect();
        let status = EnumSelectField::new(user.status, options);
        Self {
            previous: user,
            name,
            status,
            pending_mutation: None,
        }
    }

    /// Loaded baseline record.
    #[must_use]
    pub fn previous(&self) -> &User {
        &self.previous
    }

    /// The typed `name` text field.
    #[must_use]
    pub fn name(&self) -> &TextField {
        &self.name
    }

    /// The typed `status` enum-select field.
    #[must_use]
    pub fn status(&self) -> &EnumSelectField<UserStatus> {
        &self.status
    }

    /// The currently staged mutation id, if any.
    #[must_use]
    pub const fn pending_mutation(&self) -> Option<MutationId> {
        self.pending_mutation
    }

    /// Updates raw `name` input.
    pub fn set_name(&mut self, raw: impl Into<String>) {
        self.name.set_raw(raw);
    }

    /// Updates raw `status` selection by canonical label.
    pub fn set_status_raw(&mut self, raw: impl Into<String>) {
        self.status.set_raw(raw);
    }

    /// Selects a typed [`UserStatus`].
    pub fn select_status(&mut self, status: UserStatus) {
        self.status.select(&status);
    }

    /// Whether any field differs from the loaded baseline.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.name.is_dirty() || self.status.is_dirty()
    }

    /// Validates fields and builds a sparse [`SaveSubmission<Users>`].
    pub fn build_submission(&self) -> Result<SaveSubmission<Users>, FormSubmitError<Users>> {
        let mut invalid = Vec::new();
        if let Some(err) = self.name.error() {
            invalid.push((UserField::Name, err.clone()));
        }
        if let Some(err) = self.status.error() {
            invalid.push((UserField::Status, err.clone()));
        }
        if !invalid.is_empty() {
            return Err(FormSubmitError::InvalidFields(invalid));
        }

        let mut patch = UpdatePatch::<Users>::new();
        if self.name.is_dirty()
            && let Some(name) = self.name.parsed()
        {
            patch.set(UserField::Name, FilterValue::Text(name.clone()));
        }
        if self.status.is_dirty()
            && let Some(status) = self.status.parsed()
        {
            patch.set(
                UserField::Status,
                FilterValue::Text(status.as_str().to_owned()),
            );
        }

        if patch.is_empty() {
            return Err(FormSubmitError::NotDirty);
        }

        Ok(SaveSubmission {
            patch,
            previous: self.previous.clone(),
        })
    }

    /// Saves the dirty form by staging an optimistic overlay on `replica` and
    /// starting the undo window on `coordinator`.
    pub fn save(
        &mut self,
        replica: &mut Replica<Users>,
        coordinator: &mut MutationCoordinator<Users>,
    ) -> Result<MutationId, FormSubmitError<Users>> {
        let submission = self.build_submission()?;
        let optimistic =
            apply_user_patch(&submission.previous, &submission.patch).map_err(|errs| {
                FormSubmitError::InvalidFields(
                    errs.into_iter()
                        .map(|(f, msg)| (f, gpui_admin_ui::form::FieldError::Rule(msg)))
                        .collect(),
                )
            })?;
        let id = submission.previous.id;
        let mutation_id = coordinator.stage_update(
            replica,
            id,
            submission.patch,
            submission.previous,
            optimistic,
        );
        self.pending_mutation = Some(mutation_id);
        Ok(mutation_id)
    }

    /// Revokes the pending mutation during its undo window.
    pub fn undo(
        &mut self,
        replica: &mut Replica<Users>,
        coordinator: &mut MutationCoordinator<Users>,
    ) -> bool {
        let Some(mutation_id) = self.pending_mutation else {
            return false;
        };
        let revoked = coordinator.revoke(replica, mutation_id);
        if revoked {
            self.pending_mutation = None;
        }
        revoked
    }

    /// Applies a provider settlement back to the edit form:
    /// - Confirmed: graduates baselines to the canonical record.
    /// - FieldValidation: routes backend errors onto the exact fields.
    /// - Failed: preserves dirty operator input for retry/discard.
    pub fn apply_settlement(&mut self, settlement: &Settlement<Users>) {
        self.pending_mutation = None;
        match settlement {
            Settlement::Confirmed(canonical) => {
                self.previous = (**canonical).clone();
                self.name.reset_baseline(canonical.name.clone());
                self.status.reset_baseline(canonical.status);
            }
            Settlement::FieldValidation { errors, .. } => {
                for (field, message) in errors {
                    match field {
                        UserField::Name => self.name.apply_backend_error(message.clone()),
                        UserField::Status => self.status.apply_backend_error(message.clone()),
                        _ => {}
                    }
                }
            }
            Settlement::Failed { .. } => {}
        }
    }
}

/// GPUI view hosting the tracer edit form over `gpui-component`'s
/// entity-held [`InputState`](gpui_component::input::InputState) and
/// [`SelectState`](gpui_component::select::SelectState).
pub struct TracerUserEditPanel {
    form: TracerUserEditForm,
    name_binding: TextFieldBinding,
    status_binding: EnumSelectBinding,
}

impl TracerUserEditPanel {
    /// Mounts the edit panel for `user`, binding `name` to `InputState` and
    /// `status` to `SelectState`.
    pub fn new(user: User, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let form = TracerUserEditForm::new(user);
        let initial_name = SharedString::from(form.name().raw().to_owned());
        let name_binding = TextFieldBinding::new(initial_name, window, cx, |this, raw, _cx| {
            this.form.set_name(raw);
        });

        let labels: Vec<SharedString> = form
            .status()
            .options()
            .iter()
            .map(|opt| SharedString::from(opt.label.clone()))
            .collect();
        let selected_index = form.status().selected_index();
        let status_binding =
            EnumSelectBinding::new(labels, selected_index, window, cx, |this, raw, _cx| {
                if let Some(label) = raw {
                    this.form.set_status_raw(label);
                }
            });

        Self {
            form,
            name_binding,
            status_binding,
        }
    }

    /// Access to the underlying parse-preserving form controller.
    #[must_use]
    pub fn form(&self) -> &TracerUserEditForm {
        &self.form
    }

    /// Mutable access to the underlying parse-preserving form controller.
    pub fn form_mut(&mut self) -> &mut TracerUserEditForm {
        &mut self.form
    }
}

impl Render for TracerUserEditPanel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(Input::new(self.name_binding.input()))
            .child(Select::new(self.status_binding.select()))
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};
    use std::time::Duration;

    use gpui_admin_conformance::mock::{MockOp, MockProvider};
    use gpui_admin_core::mutation::{MutationCoordinator, MutationState, Settlement};
    use gpui_admin_core::provider::{
        Capabilities, DataProvider, PaginationMode, Query, Window as QueryWindow,
    };
    use gpui_admin_core::replica::{QueryKey, Replica};
    use uuid::Uuid;

    use super::*;
    use crate::tracer::resource::{CreateUser, mock_users};

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
                return output;
            }
            std::thread::yield_now();
        }
    }

    fn setup() -> (MockProvider, Replica<Users>, QueryKey<Users>, User) {
        let provider = MockProvider::new(Capabilities {
            pagination: PaginationMode::RandomAccess,
            counting: true,
            search: true,
            ..Capabilities::minimal()
        })
        .with_resource(mock_users());

        let created = block_on(provider.create::<Users>(&CreateUser {
            org_id: Uuid::from_u128(1),
            name: "Ada Lovelace".to_owned(),
            email: "ada@example.com".to_owned(),
            status: UserStatus::Active,
            last_seen_at: None,
        }))
        .expect("seed user");

        let mut replica = Replica::<Users>::new(|u| u.id);
        let key = QueryKey::from_query(&Query::new());
        block_on(replica.fetch_window(
            key.clone(),
            QueryWindow::Range { offset: 0, len: 10 },
            &provider,
        ))
        .expect("fetch");

        // Clear calls recorded during seed/initial read? Instead, count mutation calls specifically.
        (provider, replica, key, created)
    }

    fn mutation_call_count(provider: &MockProvider) -> usize {
        provider
            .calls()
            .into_iter()
            .filter(|c| {
                matches!(
                    c.op,
                    MockOp::Update | MockOp::Delete | MockOp::UpdateMany | MockOp::DeleteMany
                )
            })
            .count()
    }

    #[test]
    fn dirty_tracer_form_save_then_undo_restores_list_and_records_zero_mutations() {
        let (provider, mut replica, key, user) = setup();
        let mut coordinator = MutationCoordinator::<Users>::new(Duration::from_secs(5));
        let mut form = TracerUserEditForm::new(user);

        form.set_name("Grace Hopper");
        form.select_status(UserStatus::Suspended);
        assert!(form.is_dirty());

        // Press save -> staged overlay immediately visible in the list view.
        let mid = form
            .save(&mut replica, &mut coordinator)
            .expect("stage save");
        assert_eq!(coordinator.state(mid), Some(MutationState::Staged));
        let staged_row = replica
            .entry(&key)
            .expect("entry")
            .row(0, replica.store())
            .expect("row 0")
            .expect("ok");
        assert_eq!(staged_row.name, "Grace Hopper");
        assert_eq!(staged_row.status, UserStatus::Suspended);

        // Click undo within the window -> original value restored, zero mutations dispatched.
        coordinator.advance(Duration::from_secs(2));
        assert!(form.undo(&mut replica, &mut coordinator));
        let restored_row = replica
            .entry(&key)
            .expect("entry")
            .row(0, replica.store())
            .expect("row 0")
            .expect("ok");
        assert_eq!(restored_row.name, "Ada Lovelace");
        assert_eq!(restored_row.status, UserStatus::Active);

        // Advance well past window and verify zero mutation calls on mock provider.
        coordinator.advance(Duration::from_secs(10));
        let settlements = block_on(coordinator.dispatch_due(&mut replica, &provider));
        assert!(settlements.is_empty());
        assert_eq!(mutation_call_count(&provider), 0);
    }

    #[test]
    fn dirty_tracer_form_save_without_undo_confirms_and_graduates_overlay() {
        let (provider, mut replica, key, user) = setup();
        let user_id = user.id;
        let mut coordinator = MutationCoordinator::<Users>::new(Duration::from_secs(5));
        let mut form = TracerUserEditForm::new(user);

        form.set_name("Grace Hopper");
        form.select_status(UserStatus::Suspended);
        let mid = form
            .save(&mut replica, &mut coordinator)
            .expect("stage save");
        assert!(replica.store().has_overlay(&user_id));

        // Undo window elapses -> dispatch to mock -> mock confirms.
        coordinator.advance(Duration::from_secs(5));
        let settlements = block_on(coordinator.dispatch_due(&mut replica, &provider));
        assert_eq!(settlements.len(), 1);
        assert_eq!(settlements[0].0, mid);
        assert!(matches!(settlements[0].1, Settlement::Confirmed(_)));
        assert_eq!(mutation_call_count(&provider), 1);

        // Overlay graduates and list shows canonical value.
        assert!(!replica.store().has_overlay(&user_id));
        let row = replica
            .entry(&key)
            .expect("entry")
            .row(0, replica.store())
            .expect("row 0")
            .expect("ok");
        assert_eq!(row.name, "Grace Hopper");
        assert_eq!(row.status, UserStatus::Suspended);

        // Form applies settlement and becomes clean against the new canonical baseline.
        form.apply_settlement(&settlements[0].1);
        assert!(!form.is_dirty());
        assert_eq!(form.previous().name, "Grace Hopper");
    }
}
