-- The parts of the production project the forum reads, for local tests only.
create table if not exists auth.sessions (id uuid primary key, user_id uuid not null, aal text, created_at timestamptz default now(), not_after timestamptz);
create table if not exists public.dashboard_users (
  id uuid primary key, email text not null, full_name text not null default '', username text,
  preferred_language text not null default 'en', role text not null default 'customer',
  status text not null default 'active', email_verified_at timestamptz, last_login_at timestamptz,
  created_at timestamptz not null default now()
);
alter table public.dashboard_users enable row level security;
revoke all on public.dashboard_users from public, anon, authenticated;
