-- Demo rows for the showcase Backend, applied after showcase-backend.sql.
-- Fixed ids and timestamps keep captures reproducible.

insert into showcase.organizations (id, name, plan, created_at) values
    ('00000000-0000-4000-8000-000000000001', 'Acme Corp', 'pro',  '2026-01-05 09:00:00+00'),
    ('00000000-0000-4000-8000-000000000002', 'Globex',    'free', '2026-02-11 14:30:00+00');

insert into showcase.users (id, org_id, name, email, status, last_seen_at, created_at) values
    ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-000000000001', 'Ada Lovelace',  'ada@acme.example',    'active',    '2026-03-01 08:15:00+00', '2026-01-06 10:00:00+00'),
    ('00000000-0000-4000-8000-000000000102', '00000000-0000-4000-8000-000000000001', 'Alan Turing',   'alan@acme.example',   'suspended', null,                     '2026-01-07 11:00:00+00'),
    ('00000000-0000-4000-8000-000000000103', '00000000-0000-4000-8000-000000000002', 'Grace Hopper',  'grace@globex.example', 'invited',  null,                     '2026-02-12 09:45:00+00');

insert into showcase.tickets (id, org_id, assignee_id, title, body, priority, open, created_at, updated_at) values
    ('00000000-0000-4000-8000-000000000201', '00000000-0000-4000-8000-000000000001', '00000000-0000-4000-8000-000000000101', 'Invoice export fails', 'CSV export times out above 10k rows.', 'high',   true,  '2026-03-02 09:00:00+00', '2026-03-02 09:00:00+00'),
    ('00000000-0000-4000-8000-000000000202', '00000000-0000-4000-8000-000000000001', null,                                   'Add dark mode',        null,                                   'low',    true,  '2026-03-03 12:00:00+00', '2026-03-03 12:00:00+00'),
    ('00000000-0000-4000-8000-000000000203', '00000000-0000-4000-8000-000000000002', '00000000-0000-4000-8000-000000000103', 'SSO login loop',       'Redirect loop after IdP callback.',    'urgent', false, '2026-02-20 16:20:00+00', '2026-02-21 08:05:00+00');
