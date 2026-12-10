//! Hand-written `Resource` and `FieldIdent` implementations for the tracer
//! `Users` resource, plus its `MockResource` binding.

use gpui_admin_conformance::mock::MockResource;
use gpui_admin_core::provider::{FieldIdent, FilterValue, Resource, UpdatePatch};
use time::OffsetDateTime;
use uuid::Uuid;

use super::schema::user::{User, UserField, UserStatus};

/// Marker type for the tracer `users` Resource.
pub struct Users;

/// Payload for creating a `User` — excludes server-owned `id` and `created_at`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CreateUser {
    pub org_id: Uuid,
    pub name: String,
    pub email: String,
    pub status: UserStatus,
    pub last_seen_at: Option<OffsetDateTime>,
}

impl FieldIdent for UserField {
    const COUNT: usize = 7;

    fn index(self) -> usize {
        self as usize
    }

    fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::OrgId => "org_id",
            Self::Name => "name",
            Self::Email => "email",
            Self::Status => "status",
            Self::LastSeenAt => "last_seen_at",
            Self::CreatedAt => "created_at",
        }
    }
}

impl Resource for Users {
    const KEY: &'static str = "users";
    type Record = User;
    type Id = Uuid;
    type Field = UserField;
    type CreatePayload = CreateUser;
}

/// Applies a sparse [`UpdatePatch`] onto a baseline [`User`] record.
pub fn apply_user_patch(
    base: &User,
    patch: &UpdatePatch<Users>,
) -> Result<User, Vec<(UserField, String)>> {
    let mut updated = base.clone();
    let mut errors = Vec::new();
    for field in UserField::ALL {
        if let Some(value) = patch.get(field)
            && let Err(msg) = set_user_field(&mut updated, field, value)
        {
            errors.push((field, msg));
        }
    }
    if errors.is_empty() {
        Ok(updated)
    } else {
        Err(errors)
    }
}

fn set_user_field(record: &mut User, field: UserField, value: &FilterValue) -> Result<(), String> {
    match (field, value) {
        (UserField::Id | UserField::CreatedAt, _) => Err("server-owned field is read-only".into()),
        (UserField::OrgId, FilterValue::Uuid(id)) => {
            record.org_id = *id;
            Ok(())
        }
        (UserField::Name, FilterValue::Text(name)) if name.trim().is_empty() => {
            Err("name must not be blank".into())
        }
        (UserField::Name, FilterValue::Text(name)) => {
            record.name.clone_from(name);
            Ok(())
        }
        (UserField::Email, FilterValue::Text(email)) if !email.contains('@') => {
            Err("email must contain '@'".into())
        }
        (UserField::Email, FilterValue::Text(email)) => {
            record.email.clone_from(email);
            Ok(())
        }
        (UserField::Status, FilterValue::Text(raw)) => match UserStatus::parse(raw) {
            Some(status) => {
                record.status = status;
                Ok(())
            }
            None => Err(format!("unknown status `{raw}`")),
        },
        (UserField::LastSeenAt, FilterValue::TimestampAware(ts)) => {
            record.last_seen_at = Some(*ts);
            Ok(())
        }
        (UserField::LastSeenAt, FilterValue::Null) => {
            record.last_seen_at = None;
            Ok(())
        }
        (field, value) => Err(format!("unexpected value {value:?} for {field:?}")),
    }
}

fn get_user_field(record: &User, field: UserField) -> FilterValue {
    match field {
        UserField::Id => FilterValue::Uuid(record.id),
        UserField::OrgId => FilterValue::Uuid(record.org_id),
        UserField::Name => FilterValue::Text(record.name.clone()),
        UserField::Email => FilterValue::Text(record.email.clone()),
        UserField::Status => FilterValue::Text(record.status.as_str().to_owned()),
        UserField::LastSeenAt => record
            .last_seen_at
            .map_or(FilterValue::Null, FilterValue::TimestampAware),
        UserField::CreatedAt => FilterValue::TimestampAware(record.created_at),
    }
}

/// Deterministic UUID from a sequence number for mock records.
#[must_use]
pub fn seq_uuid(seq: u64) -> Uuid {
    Uuid::from_u128(u128::from(seq) + 1)
}

/// Mock binding for the tracer [`Users`] resource.
#[must_use]
pub fn mock_users() -> MockResource<Users> {
    MockResource {
        fields: || &UserField::ALL,
        id_of: |user| user.id,
        create: |seq, payload| {
            let mut errors = Vec::new();
            if payload.name.trim().is_empty() {
                errors.push((UserField::Name, "name must not be blank".to_owned()));
            }
            if !payload.email.contains('@') {
                errors.push((UserField::Email, "email must contain '@'".to_owned()));
            }
            if !errors.is_empty() {
                return Err(errors);
            }
            Ok(User {
                id: seq_uuid(seq),
                org_id: payload.org_id,
                name: payload.name.clone(),
                email: payload.email.clone(),
                status: payload.status,
                last_seen_at: payload.last_seen_at,
                created_at: OffsetDateTime::UNIX_EPOCH,
            })
        },
        get: get_user_field,
        set: set_user_field,
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use gpui_admin_conformance::mock::MockProvider;
    use gpui_admin_core::provider::{
        Capabilities, DataProvider, FieldIdent, PaginationMode, Query, Resource, Window,
    };
    use gpui_admin_core::replica::{QueryKey, Replica};
    use uuid::Uuid;

    use super::*;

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

    #[test]
    fn tracer_user_fetches_through_mock_provider_and_replica() {
        let provider = MockProvider::new(Capabilities {
            pagination: PaginationMode::RandomAccess,
            counting: true,
            search: true,
            ..Capabilities::minimal()
        })
        .with_resource(mock_users());

        let org_id = Uuid::from_u128(100);
        for i in 0..5 {
            let payload = CreateUser {
                org_id,
                name: format!("User {i}"),
                email: format!("user{i}@example.com"),
                status: UserStatus::Active,
                last_seen_at: None,
            };
            block_on(provider.create::<Users>(&payload)).expect("seed user");
        }

        let mut replica = Replica::<Users>::new(|u| u.id);
        let key = QueryKey::from_query(&Query::new());
        let issued = block_on(replica.fetch_window(
            key.clone(),
            Window::Range { offset: 0, len: 5 },
            &provider,
        ))
        .expect("fetch users");
        assert_eq!(issued, 1);

        let entry = replica.entry(&key).expect("entry");
        assert_eq!(entry.loaded_len(), 5);
        assert_eq!(entry.total(), Some(5));
        let first = entry.row(0, replica.store()).expect("row 0").expect("ok");
        assert_eq!(first.name, "User 0");
        assert_eq!(Users::KEY, "users");
        assert_eq!(UserField::COUNT, 7);
        assert_eq!(UserField::Status.name(), "status");
    }
}
