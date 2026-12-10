//! Typed forms (R6): parse-preserving fields and sparse-patch submission
//! assembly (ADR-009, CAP-018, CAP-022).

pub mod field;

pub use field::{
    EnumOption, EnumSelectBinding, EnumSelectField, FieldError, FieldMachine, TextField,
    TextFieldBinding,
};

use std::fmt;

use gpui_admin_core::provider::{Resource, UpdatePatch};

/// Sparse update submission produced by saving a dirty form (ADR-009).
pub struct SaveSubmission<R: Resource> {
    /// Only the dirty fields and their new values.
    pub patch: UpdatePatch<R>,
    /// Loaded baseline record before edits.
    pub previous: R::Record,
}

/// Failure when assembling a form save submission.
pub enum FormSubmitError<R: Resource> {
    /// One or more fields currently hold parse, rule, or backend errors.
    InvalidFields(Vec<(R::Field, FieldError)>),
    /// A cross-field validation rule rejected the submission.
    CrossField(String),
    /// No field is dirty; nothing to save.
    NotDirty,
}

impl<R: Resource> Clone for FormSubmitError<R> {
    fn clone(&self) -> Self {
        match self {
            Self::InvalidFields(fields) => Self::InvalidFields(fields.clone()),
            Self::CrossField(msg) => Self::CrossField(msg.clone()),
            Self::NotDirty => Self::NotDirty,
        }
    }
}

impl<R: Resource> fmt::Debug for FormSubmitError<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFields(fields) => f.debug_tuple("InvalidFields").field(fields).finish(),
            Self::CrossField(msg) => f.debug_tuple("CrossField").field(msg).finish(),
            Self::NotDirty => f.write_str("NotDirty"),
        }
    }
}

impl<R: Resource> PartialEq for FormSubmitError<R> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::InvalidFields(a), Self::InvalidFields(b)) => a == b,
            (Self::CrossField(a), Self::CrossField(b)) => a == b,
            (Self::NotDirty, Self::NotDirty) => true,
            _ => false,
        }
    }
}

impl<R: Resource> Eq for FormSubmitError<R> {}

#[cfg(test)]
mod tests {
    use gpui_admin_core::provider::{FieldIdent, FilterValue, Resource, UpdatePatch};

    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Status {
        Active,
        Suspended,
        Invited,
    }

    impl Status {
        fn as_str(self) -> &'static str {
            match self {
                Self::Active => "active",
                Self::Suspended => "suspended",
                Self::Invited => "invited",
            }
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct SampleUser {
        id: u64,
        name: String,
        status: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    #[allow(dead_code)]
    enum SampleField {
        Id,
        Name,
        Status,
    }

    impl FieldIdent for SampleField {
        const COUNT: usize = 3;

        fn index(self) -> usize {
            self as usize
        }

        fn name(self) -> &'static str {
            match self {
                Self::Id => "id",
                Self::Name => "name",
                Self::Status => "status",
            }
        }
    }

    struct SampleUsers;

    impl Resource for SampleUsers {
        const KEY: &'static str = "sample_users";
        type Record = SampleUser;
        type Id = u64;
        type Field = SampleField;
        type CreatePayload = String;
    }

    #[test]
    fn text_field_preserves_parsed_value_through_domain_rule_failure() {
        let mut field = TextField::new("Ada").required().max_len(5);
        assert!(!field.is_dirty());
        assert!(field.is_valid());

        // Violates max_len(5), but parsed value is preserved!
        field.set_raw("Alexander");
        assert!(field.is_dirty());
        assert!(!field.is_valid());
        assert_eq!(field.raw(), "Alexander");
        assert_eq!(field.parsed().map(String::as_str), Some("Alexander"));
        assert!(matches!(field.error(), Some(FieldError::Rule(_))));

        // Fixing the input clears the error and keeps dirty tracking accurate.
        field.set_raw("Grace");
        assert!(field.is_dirty());
        assert!(field.is_valid());
        assert_eq!(field.parsed().map(String::as_str), Some("Grace"));

        // Reverting to baseline clears dirty flag.
        field.set_raw("Ada");
        assert!(!field.is_dirty());
        assert!(field.is_valid());
    }

    #[test]
    fn text_field_preserves_raw_input_on_parse_failure() {
        let mut field = TextField::with_parser("ok", |raw| {
            if raw.starts_with('!') {
                Err("cannot start with '!'".to_owned())
            } else {
                Ok(raw.to_owned())
            }
        });
        field.set_raw("!bad");
        assert_eq!(field.raw(), "!bad");
        assert_eq!(field.parsed(), None);
        assert_eq!(
            field.error(),
            Some(&FieldError::Parse("cannot start with '!'".to_owned()))
        );
        assert!(field.is_dirty());
    }

    #[test]
    fn enum_select_preserves_parsed_variant_through_domain_rule_failure() {
        let options = vec![
            EnumOption::new(Status::Active, "active"),
            EnumOption::new(Status::Suspended, "suspended"),
            EnumOption::new(Status::Invited, "invited"),
        ];
        // Domain rule: cannot transition directly to Invited.
        let mut field = EnumSelectField::new(Status::Active, options).with_rule(|s| {
            if *s == Status::Invited {
                Err("cannot revert active user to invited".to_owned())
            } else {
                Ok(())
            }
        });

        assert!(!field.is_dirty());
        assert!(field.is_valid());

        // Select Invited -> domain rule fails, parsed variant is STILL preserved!
        field.set_raw("invited");
        assert_eq!(field.parsed(), Some(&Status::Invited));
        assert_eq!(field.selected_index(), Some(2));
        assert!(matches!(field.error(), Some(FieldError::Rule(_))));
        assert!(field.is_dirty());
        assert!(!field.is_valid());

        // Unknown raw value -> parse error clears parsed value, keeps raw.
        field.set_raw("deleted");
        assert_eq!(field.raw(), "deleted");
        assert_eq!(field.parsed(), None);
        assert!(matches!(field.error(), Some(FieldError::Parse(_))));

        // Valid transition -> clean error, dirty true.
        field.select(&Status::Suspended);
        assert_eq!(field.parsed(), Some(&Status::Suspended));
        assert!(field.is_dirty());
        assert!(field.is_valid());
    }

    #[test]
    fn backend_validation_overrides_client_verdict_and_preserves_value() {
        let mut field = TextField::new("Ada").required();
        field.set_raw("Grace");
        assert!(field.is_valid());

        field.apply_backend_error("name already taken");
        assert!(!field.is_valid());
        assert_eq!(field.parsed().map(String::as_str), Some("Grace"));
        assert_eq!(
            field.error(),
            Some(&FieldError::Backend("name already taken".to_owned()))
        );
    }

    #[test]
    fn dirty_fields_assemble_sparse_patch_with_previous_baseline() {
        let previous = SampleUser {
            id: 42,
            name: "Ada".to_owned(),
            status: "active".to_owned(),
        };
        let mut name = TextField::new(previous.name.clone()).required();
        let status = EnumSelectField::new(
            Status::Active,
            vec![
                EnumOption::new(Status::Active, "active"),
                EnumOption::new(Status::Suspended, "suspended"),
            ],
        );

        // Only edit `name`; leave `status` clean.
        name.set_raw("Grace");

        let mut patch = UpdatePatch::<SampleUsers>::new();
        if name.is_dirty()
            && let Some(val) = name.parsed()
        {
            patch.set(SampleField::Name, FilterValue::Text(val.clone()));
        }
        if status.is_dirty()
            && let Some(val) = status.parsed()
        {
            patch.set(SampleField::Status, FilterValue::Text(val.as_str().into()));
        }

        let submission = SaveSubmission {
            patch,
            previous: previous.clone(),
        };
        assert_eq!(submission.patch.len(), 1);
        assert_eq!(
            submission.patch.get(SampleField::Name),
            Some(&FilterValue::Text("Grace".into()))
        );
        assert!(submission.patch.get(SampleField::Status).is_none());
        assert_eq!(submission.previous, previous);
    }
}
