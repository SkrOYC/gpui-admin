#[gpui_admin_macros::check_drift]
pub mod fixture {
    pub const SNAPSHOT_FORMAT: u32 = 1;

    pub mod user {
        pub struct FieldMeta {
            pub name: &'static str,
            pub field: UserField,
            pub nullable: bool,
            pub server_owned: bool,
        }

        pub struct User {
            pub id: i64,
        }

        #[derive(Clone, Copy)]
        pub enum UserField {
            Id = 0,
        }

        pub const FIELDS: &[FieldMeta] = &[
            FieldMeta { name: "id", field: UserField::Id, nullable: false, server_owned: true },
        ];
    }
}
