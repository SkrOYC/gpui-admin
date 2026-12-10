-- Catalog half of the `stock` pair (paired with api.json, OpenAPI 3.0).
create schema eq_stock;

create table eq_stock.warehouses (
    id        serial primary key,
    code      text not null unique,
    opened_on date not null,
    active    boolean not null default true
);

create table eq_stock.items (
    id           bigserial primary key,
    warehouse_id integer not null references eq_stock.warehouses(id),
    sku          text not null,
    quantity     integer not null default 0,
    weight_kg    real,
    unit_price   numeric not null,
    updated_at   timestamptz not null default now(),
    attrs        json
);
