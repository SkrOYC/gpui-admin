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
            pub email: String,
            pub bio: Option<String>,
        }

        #[derive(Clone, Copy)]
        pub enum UserField {
            Id = 0,
            Email = 1,
            Bio = 2,
        }

        pub const FIELDS: &[FieldMeta] = &[
            FieldMeta { name: "id", field: UserField::Id, nullable: false, server_owned: true },
            FieldMeta { name: "email", field: UserField::Email, nullable: false, server_owned: false },
            FieldMeta { name: "bio", field: UserField::Bio, nullable: true, server_owned: false },
        ];
    }

    pub struct FieldSpec;
    impl FieldSpec {
        pub fn required(self, _: bool) -> Self { self }
    }

    pub struct Builder;
    impl Builder {
        pub fn new() -> Self { Self }
        pub fn field<T, F>(self, _: T, f: F) -> Self where F: FnOnce(FieldSpec) -> FieldSpec {
            let _ = f(FieldSpec);
            self
        }
        pub fn projection<T>(self, _: &[T]) -> Self { self }
        pub fn relation(self, _: &str, _: &str) -> Self { self }
    }

    pub fn users_resource() -> Builder {
        Builder::new()
            .field(user::UserField::Email, |f| f.required(true))
            .field(user::UserField::Bio, |f| f.required(false))
            .projection(&[user::UserField::Id, user::UserField::Email])
            .relation("self", "users")
    }
}
