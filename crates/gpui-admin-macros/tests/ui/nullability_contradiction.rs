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
            pub bio: Option<String>,
        }

        #[derive(Clone, Copy)]
        pub enum UserField {
            Id = 0,
            Bio = 1,
        }

        pub const FIELDS: &[FieldMeta] = &[
            FieldMeta { name: "id", field: UserField::Id, nullable: false, server_owned: true },
            FieldMeta { name: "bio", field: UserField::Bio, nullable: true, server_owned: false },
        ];
    }

    pub struct FieldSpec;
    impl FieldSpec {
        pub fn new<T>(_: T) -> Self { Self }
        pub fn required(self, _: bool) -> Self { self }
    }

    pub struct Builder;
    impl Builder {
        pub fn new() -> Self { Self }
        pub fn field<T, F>(self, _: T, f: F) -> Self where F: FnOnce(FieldSpec) -> FieldSpec {
            let _ = f(FieldSpec);
            self
        }
    }

    pub fn users_resource() -> Builder {
        Builder::new()
            .field(user::UserField::Bio, |f| f.required(true))
    }
}
