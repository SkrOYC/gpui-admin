use std::any::TypeId;

use gpui_admin::__private::core::derived::{DefaultNamespace, DerivedResource, SnapshotNamespace};

#[gpui_admin::snapshot(binding = "billing", core = ::gpui_admin::__private::core)]
pub mod billing_schema {
    pub const SNAPSHOT_FORMAT: u32 = 2;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum FieldKind {
        I64,
    }

    pub mod user {
        use super::FieldKind;

        #[derive(
            Clone,
            Debug,
            PartialEq,
            Eq,
            gpui_admin::serde::Serialize,
            gpui_admin::serde::Deserialize,
        )]
        pub struct User {
            pub id: i64,
        }

        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum UserField {
            Id,
        }

        pub struct FieldMeta {
            pub field: UserField,
            pub name: &'static str,
            pub nullable: bool,
            pub server_owned: bool,
            pub unique: bool,
            pub kind: FieldKind,
        }

        pub const FIELDS: &[FieldMeta] = &[FieldMeta {
            field: UserField::Id,
            name: "id",
            nullable: false,
            server_owned: true,
            unique: true,
            kind: FieldKind::I64,
        }];
    }

    pub mod organization {
        use super::FieldKind;

        #[derive(
            Clone,
            Debug,
            PartialEq,
            Eq,
            gpui_admin::serde::Serialize,
            gpui_admin::serde::Deserialize,
        )]
        pub struct Organization {
            pub id: i64,
        }

        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum OrganizationField {
            Id,
        }

        pub struct FieldMeta {
            pub field: OrganizationField,
            pub name: &'static str,
            pub nullable: bool,
            pub server_owned: bool,
            pub unique: bool,
            pub kind: FieldKind,
        }

        pub const FIELDS: &[FieldMeta] = &[FieldMeta {
            field: OrganizationField::Id,
            name: "id",
            nullable: false,
            server_owned: true,
            unique: true,
            kind: FieldKind::I64,
        }];
    }
}

#[gpui_admin::resource_snapshot(
    format = 2,
    binding = "backoffice",
    core = ::gpui_admin::__private::core
)]
pub mod backoffice_account {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum FieldKind {
        I64,
    }

    #[derive(
        Clone, Debug, PartialEq, Eq, gpui_admin::serde::Serialize, gpui_admin::serde::Deserialize,
    )]
    pub struct BackofficeAccount {
        pub id: i64,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum BackofficeAccountField {
        Id,
    }

    pub struct FieldMeta {
        pub field: BackofficeAccountField,
        pub name: &'static str,
        pub nullable: bool,
        pub server_owned: bool,
        pub unique: bool,
        pub kind: FieldKind,
    }

    pub const FIELDS: &[FieldMeta] = &[FieldMeta {
        field: BackofficeAccountField::Id,
        name: "id",
        nullable: false,
        server_owned: true,
        unique: true,
        kind: FieldKind::I64,
    }];
}

#[gpui_admin::resource_snapshot(
    format = 2,
    binding = "backoffice",
    namespace = crate::backoffice_account::Namespace,
    core = ::gpui_admin::__private::core
)]
pub mod backoffice_project {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum FieldKind {
        I64,
    }

    #[derive(
        Clone, Debug, PartialEq, Eq, gpui_admin::serde::Serialize, gpui_admin::serde::Deserialize,
    )]
    pub struct BackofficeProject {
        pub id: i64,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum BackofficeProjectField {
        Id,
    }

    pub struct FieldMeta {
        pub field: BackofficeProjectField,
        pub name: &'static str,
        pub nullable: bool,
        pub server_owned: bool,
        pub unique: bool,
        pub kind: FieldKind,
    }

    pub const FIELDS: &[FieldMeta] = &[FieldMeta {
        field: BackofficeProjectField::Id,
        name: "id",
        nullable: false,
        server_owned: true,
        unique: true,
        kind: FieldKind::I64,
    }];
}

#[gpui_admin::snapshot(core = ::gpui_admin::__private::core)]
pub mod default_schema {
    pub const SNAPSHOT_FORMAT: u32 = 2;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum FieldKind {
        I64,
    }

    pub mod user {
        use super::FieldKind;

        #[derive(
            Clone,
            Debug,
            PartialEq,
            Eq,
            gpui_admin::serde::Serialize,
            gpui_admin::serde::Deserialize,
        )]
        pub struct User {
            pub id: i64,
        }

        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum UserField {
            Id,
        }

        pub struct FieldMeta {
            pub field: UserField,
            pub name: &'static str,
            pub nullable: bool,
            pub server_owned: bool,
            pub unique: bool,
            pub kind: FieldKind,
        }

        pub const FIELDS: &[FieldMeta] = &[FieldMeta {
            field: UserField::Id,
            name: "id",
            nullable: false,
            server_owned: true,
            unique: true,
            kind: FieldKind::I64,
        }];
    }
}

#[test]
fn snapshot_macro_emits_one_namespace_shared_by_every_resource() {
    assert_eq!(billing_schema::Namespace::BINDING, "billing");
    assert_eq!(billing_schema::Namespace::binding_key(), "billing");
    assert_eq!(
        TypeId::of::<billing_schema::Namespace>(),
        TypeId::of::<<billing_schema::user::User as DerivedResource>::Namespace>()
    );
    assert_eq!(
        TypeId::of::<billing_schema::Namespace>(),
        TypeId::of::<<billing_schema::organization::Organization as DerivedResource>::Namespace>()
    );
    assert_ne!(
        TypeId::of::<billing_schema::Namespace>(),
        TypeId::of::<DefaultNamespace>()
    );
}

#[test]
fn different_binding_arguments_emit_distinct_namespace_types() {
    assert_eq!(billing_schema::Namespace::BINDING, "billing");
    assert_eq!(backoffice_account::Namespace::BINDING, "backoffice");
    assert_ne!(
        TypeId::of::<billing_schema::Namespace>(),
        TypeId::of::<backoffice_account::Namespace>()
    );
    assert_eq!(
        TypeId::of::<backoffice_account::Namespace>(),
        TypeId::of::<<backoffice_account::BackofficeAccount as DerivedResource>::Namespace>()
    );
    assert_eq!(
        TypeId::of::<backoffice_account::Namespace>(),
        TypeId::of::<<backoffice_project::BackofficeProject as DerivedResource>::Namespace>()
    );
}

#[test]
fn snapshot_without_binding_uses_default_namespace() {
    assert_eq!(default_schema::Namespace::BINDING, "default");
    assert_eq!(
        TypeId::of::<default_schema::Namespace>(),
        TypeId::of::<DefaultNamespace>()
    );
    assert_eq!(
        TypeId::of::<DefaultNamespace>(),
        TypeId::of::<<default_schema::user::User as DerivedResource>::Namespace>()
    );
}
