#[gpui_admin_macros::check_drift]
pub mod fixture {
    pub const SNAPSHOT_FORMAT: u32 = 2;

    pub mod user {
        pub struct FieldMeta {
            pub name: &'static str,
            pub field: UserField,
            pub nullable: bool,
            pub server_owned: bool,
        }

        pub struct User {
            pub id: i64,
            pub org_id: i64,
        }

        #[derive(Clone, Copy)]
        pub enum UserField {
            Id = 0,
            OrgId = 1,
        }

        pub const FIELDS: &[FieldMeta] = &[
            FieldMeta { name: "id", field: UserField::Id, nullable: false, server_owned: true },
            FieldMeta { name: "org_id", field: UserField::OrgId, nullable: false, server_owned: false },
        ];
    }

    pub struct Builder;
    impl Builder {
        pub fn new() -> Self { Self }
        pub fn relation(self, _: &str, _: &str) -> Self { self }
    }

    pub fn users_resource() -> Builder {
        Builder::new()
            .relation("org", "orgs")
    }
}
