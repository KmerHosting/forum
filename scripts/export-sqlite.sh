#!/usr/bin/env bash
# Writes what the new forum imports from the previous one:
#   sudo scripts/export-sqlite.sh /var/lib/kmerhosting/forum/forum.sqlite /root/forum-export.json
# Needs the sqlite3 command. The source is only read: the export works on a copy made by .backup.
# The export holds the authors' e-mail addresses, used to find their KmerHosting account, so only
# root can read it. Remove it after the import. Passwords, sessions and reports are not exported.
set -euo pipefail
umask 077
source="${1:?usage: export-sqlite.sh <forum.sqlite> <export.json>}"
target="${2:?usage: export-sqlite.sh <forum.sqlite> <export.json>}"
[[ -f "$source" ]] || { echo "No such file: $source" >&2; exit 1; }
[[ ! -e "$target" ]] || { echo "$target already exists." >&2; exit 1; }
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
sqlite3 -readonly "$source" ".backup '$work/copy.sqlite'"
sqlite3 -readonly "$work/copy.sqlite" "
select json_object(
  'version', 1,
  'categories', (select json_group_array(json_object('id', id, 'slug', slug, 'name', name)) from categories),
  'authors', (select json_group_array(json_object('id', id, 'name', username, 'email', email, 'created_at', created_at)) from users u
    where exists (select 1 from topics t where t.author_id = u.id) or exists (select 1 from replies r where r.author_id = u.id)),
  'topics', (select json_group_array(json_object('id', id, 'category_id', category_id, 'title', title, 'body', body, 'author_id', author_id,
    'author_name', author_name, 'status', status, 'is_pinned', is_pinned, 'is_locked', is_locked, 'views', views,
    'created_at', created_at, 'updated_at', coalesce(updated_at, created_at))) from (select * from topics order by id)),
  'replies', (select json_group_array(json_object('topic_id', topic_id, 'body', body, 'author_id', author_id, 'author_name', author_name,
    'is_deleted', is_deleted, 'edited_at', edited_at, 'created_at', created_at)) from (select * from replies order by topic_id, created_at, id))
);" > "$target"
[[ -s "$target" ]] || { echo "The export is empty." >&2; exit 1; }
echo "written: $target"
