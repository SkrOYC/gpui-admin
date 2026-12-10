-- Catalog half of the `library` pair (paired with api.json, OpenAPI 3.1).
create schema eq_library;
create type eq_library.genre as enum ('fiction', 'history', 'science');

create table eq_library.authors (
    id      bigint generated always as identity primary key,
    name    text not null,
    born_on date,
    bio     text
);

create table eq_library.categories (
    id        integer primary key,
    parent_id integer references eq_library.categories(id),
    label     text not null unique
);

create table eq_library.books (
    id           uuid primary key default gen_random_uuid(),
    author_id    bigint not null references eq_library.authors(id),
    category_id  integer references eq_library.categories(id),
    title        text not null,
    genre        eq_library.genre not null,
    price        numeric(10, 2) not null,
    rating       double precision,
    pages        integer not null,
    metadata     jsonb,
    published_at timestamptz
);

create table eq_library.book_authors (
    book_id   uuid not null references eq_library.books(id),
    author_id bigint not null references eq_library.authors(id),
    primary key (book_id, author_id)
);
