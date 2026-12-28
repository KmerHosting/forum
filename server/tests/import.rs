//! From a SQLite file of the previous forum to the new database: the export script, the command,
//! and the command again. Python makes the SQLite file and stands for the sqlite3 command.

mod staff_support;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use staff_support::lab;

const OLD_FORUM: &str = r#"
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
db.executescript('''
create table categories (id integer primary key, slug text, name text);
create table users (id integer primary key, username text, email text, password_hash text, created_at text);
create table topics (id integer primary key, category_id integer, title text, slug text, body text, author_name text, author_id integer, status text, is_pinned integer, is_locked integer, views integer, created_at text, updated_at text, last_activity_at text);
create table replies (id integer primary key, topic_id integer, body text, author_name text, author_id integer, is_deleted integer, edited_at text, created_at text);
create table reports (id integer primary key, reason text);
insert into categories values (1, 'annonces', 'Annonces'), (2, 'entraide', 'Entraide'), (3, 'hebergement', 'Hebergement'), (4, 'vide', 'Vide');
insert into users values
  (1, 'Import Known', 'Import.Known@example.test', 'SECRET-HASH', '2026-10-01 08:00:00'),
  (2, 'Import Élise', 'nobody@example.test', 'SECRET-HASH', '2026-10-02 08:00:00'),
  (3, 'moderator', 'unverified@example.test', 'SECRET-HASH', '2026-10-03 08:00:00'),
  (4, 'Never wrote', 'silent@example.test', 'SECRET-HASH', '2026-10-04 08:00:00');
insert into topics values
  (900001, 1, 'Bienvenue sur le forum', 'x', 'Bonjour *tout le monde* <script>alert(1)</script>' || char(10) || '1. Une ligne', 'Import Known', 1, 'open', 1, 0, 42, '2026-10-05 10:00:00', '2026-10-05 10:00:00', '2026-10-06 10:00:00'),
  (900007, 3, 'VPS', 'y', 'Mon site est lent.', 'Import Élise', 2, 'closed', 0, 0, 3, '2026-10-07 10:00:00', '2026-10-07 10:00:00', '2026-10-07 10:00:00'),
  (900009, 2, 'Une question ancienne', 'z', 'Sans compte.', 'Passante', null, 'open', 0, 0, 0, '2026-10-08 10:00:00', '2026-10-08 10:00:00', '2026-10-08 10:00:00');
insert into replies values
  (1, 900001, 'Second, écrit plus tard', 'moderator', 3, 0, '2026-10-06 11:00:00', '2026-10-06 10:00:00'),
  (2, 900001, 'Premier', 'Import Élise', 2, 0, null, '2026-10-05 12:00:00'),
  (3, 900001, 'Supprimé', 'Passante', null, 1, null, '2026-10-06 12:00:00');
insert into reports values (1, 'A PRIVATE REPORT');
''')
db.commit()
"#;

/// `sqlite3 -readonly <file> <command>` with the two commands the script uses.
const SQLITE3: &str = r#"#!/usr/bin/env python3
import re, sqlite3, sys
assert sys.argv[1] == '-readonly'
db = sqlite3.connect('file:' + sys.argv[2] + '?mode=ro', uri=True)
copy = re.fullmatch(r"\.backup '(.*)'", sys.argv[3])
if copy:
    db.backup(sqlite3.connect(copy.group(1)))
else:
    print(db.execute(sys.argv[3]).fetchone()[0])
"#;

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn export(directory: &Path) -> std::path::PathBuf {
    let old = directory.join("forum.sqlite");
    let made = Command::new("python3")
        .args(["-c", OLD_FORUM])
        .arg(&old)
        .output()
        .unwrap();
    assert!(made.status.success(), "{}", text(&made));
    let tool = directory.join("sqlite3");
    std::fs::write(&tool, SQLITE3).unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let before = std::fs::read(&old).unwrap();
    let target = directory.join("export.json");
    let path = format!("{}:{}", directory.display(), std::env::var("PATH").unwrap());
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/export-sqlite.sh");
    let run = Command::new("bash")
        .arg(script)
        .arg(&old)
        .arg(&target)
        .env("PATH", path)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", text(&run));
    assert_eq!(
        before,
        std::fs::read(&old).unwrap(),
        "the source is only read"
    );
    target
}

#[tokio::test]
async fn the_previous_forum() {
    let Some(lab) = lab().await else { return };
    let directory = tempfile::tempdir().unwrap();
    let file = export(directory.path());
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let content = std::fs::read_to_string(&file).unwrap();
    for private in ["SECRET-HASH", "PRIVATE REPORT", "silent@example.test"] {
        assert!(!content.contains(private), "{private}");
    }

    lab.sql("
        delete from forum.topics where id between 900001 and 900009;
        delete from forum.members where is_imported or account_id in (select id from public.dashboard_users where email like '%@example.test');
        delete from public.dashboard_users where email in ('import.known@example.test', 'unverified@example.test');
        insert into public.dashboard_users (id, email, email_verified_at) values (gen_random_uuid(), 'import.known@example.test', now()), (gen_random_uuid(), 'unverified@example.test', null);
        insert into forum.members (handle) values ('Import-Elise') on conflict do nothing;
        insert into forum.categories (slug, name, topic_kinds) values ('announcements', 'News', '{announcement}'), ('off-topic', 'Other', '{discussion}'), ('shared-hosting', 'Hosting', '{question}') on conflict do nothing;
        delete from forum.settings where key = 'import_open'").await;
    let name = std::env::var("FORUM_TEST_DB").unwrap();
    let import = |more: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kmerhosting-forum"))
            .arg("import-sqlite")
            .arg(&file)
            .args(more)
            .env(
                "DATABASE_URL",
                format!("postgres://forum_app:forum_app@127.0.0.1:55432/{name}"),
            )
            .output()
            .unwrap()
    };
    let topics = "select count(*) from forum.topics where id between 900001 and 900009";

    let dry = import(&["--dry-run"]);
    assert!(dry.status.success(), "{}", text(&dry));
    assert!(
        text(&dry).contains("found: 4 authors, 3 topics, 3 replies"),
        "{}",
        text(&dry)
    );
    assert_eq!(lab.one::<i64>(topics).await, 0);
    // Closed until the owner opens it, and nothing half written.
    let closed = import(&[]);
    assert!(
        !closed.status.success() && text(&closed).contains("import_open"),
        "{}",
        text(&closed)
    );
    assert_eq!(lab.one::<i64>(topics).await, 0);

    for round in 0..2 {
        lab.sql("insert into forum.settings (key, value) values ('import_open', 'true')")
            .await;
        let done = import(&[]);
        assert!(done.status.success(), "{}", text(&done));
        let expected = [
            "written: 3 topics, 3 replies",
            "written: 0 topics, 0 replies",
        ][round];
        assert!(text(&done).contains(expected), "{}", text(&done));
        assert!(!text(&done).contains('@'), "{}", text(&done));
        assert_eq!(
            lab.one::<i64>("select count(*) from forum.settings where key = 'import_open'")
                .await,
            0
        );
    }
    // A file others can read is refused.
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(!import(&["--dry-run"]).status.success());

    type Topic = (i64, String, String, String, bool, bool, i32, String, String);
    let rows: Vec<Topic> = sqlx::query_as(
        "select t.id, t.title, t.kind, c.slug, t.is_pinned, t.is_locked, t.view_count, m.handle, to_char(t.created_at at time zone 'UTC', 'YYYY-MM-DD HH24:MI')
         from forum.topics t join forum.categories c on c.id = t.category_id join forum.members m on m.id = t.author_id
         where t.id between 900001 and 900009 order by t.id")
        .fetch_all(&lab.owner)
        .await
        .unwrap();
    let row = |id: i64,
               title: &str,
               kind: &str,
               category: &str,
               pinned,
               locked,
               views,
               author: &str,
               at: &str| {
        (
            id,
            title.to_string(),
            kind.to_string(),
            category.to_string(),
            pinned,
            locked,
            views,
            author.to_string(),
            at.to_string(),
        )
    };
    assert_eq!(
        rows,
        [
            row(
                900001,
                "Bienvenue sur le forum",
                "announcement",
                "announcements",
                true,
                false,
                42,
                "Import-Known",
                "2026-10-05 10:00"
            ),
            // Too short for the new forum, closed, and a name that was already taken.
            row(
                900007,
                "VPS (#900007)",
                "question",
                "shared-hosting",
                false,
                true,
                3,
                "Import-Elise-2",
                "2026-10-07 10:00"
            ),
            row(
                900009,
                "Une question ancienne",
                "discussion",
                "off-topic",
                false,
                false,
                0,
                "Passante",
                "2026-10-08 10:00"
            ),
        ]
    );
    let replies: Vec<(i32, String, String, String)> = sqlx::query_as(
        "select p.position, p.body_md, p.state, m.handle from forum.posts p join forum.members m on m.id = p.author_id where p.topic_id = 900001 and p.position > 1 order by p.position")
        .fetch_all(&lab.owner)
        .await
        .unwrap();
    let reply = |position, body: &str, state: &str, author: &str| {
        (
            position,
            body.to_string(),
            state.to_string(),
            author.to_string(),
        )
    };
    assert_eq!(
        replies,
        [
            reply(2, "Premier", "published", "Import-Elise-2"),
            // A name of the team without the account of the team.
            reply(3, "Second, écrit plus tard", "published", "former-member"),
            reply(4, "Supprimé", "deleted", "Passante"),
        ]
    );
    // Only a verified address finds an account.
    let accounts: Vec<(String, bool)> = sqlx::query_as("select handle, account_id is not null from forum.members where is_imported order by handle")
        .fetch_all(&lab.owner)
        .await
        .unwrap();
    let account = |handle: &str, has| (handle.to_string(), has);
    assert_eq!(
        accounts,
        [
            account("former-member", false),
            account("Import-Elise-2", false),
            account("Import-Known", true),
            account("Passante", false)
        ]
    );
    let html: String = lab
        .one("select body_html from forum.posts where topic_id = 900001 and position = 1")
        .await;
    assert!(
        !html.contains("<script") && !html.contains("<em>") && html.contains("*tout le monde*"),
        "{html}"
    );
    // The next topic takes a number after the last imported one.
    let next: i64 = lab
        .one("select nextval(pg_get_serial_sequence('forum.topics', 'id'))")
        .await;
    assert!(next > 900009, "{next}");
    lab.sql("delete from forum.topics where id between 900001 and 900009; delete from forum.members where is_imported or handle = 'Import-Elise'").await;
}
