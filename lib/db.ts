import { createHash, randomBytes } from "node:crypto";
import { mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import bcrypt from "bcryptjs";
import { DatabaseSync } from "node:sqlite";

export type Role = "member" | "moderator" | "admin";
export type User = { id: number; username: string; email: string; role: Role; status: "active" | "suspended"; created_at: string };
type Category = { id: number; slug: string; name: string; description: string };
type Topic = { id: number; title: string; slug: string; author_name: string; category_id: number; category_name: string; reply_count: number; views: number; is_pinned: number; is_locked: number; status: string; created_at: string; last_activity_at: string };

const defaultPath = join(process.cwd(), "data", "forum.sqlite");
const databasePath = process.env.FORUM_DATABASE_PATH || defaultPath;
let database: DatabaseSync | undefined;

function getDatabase() {
  if (!database) {
    mkdirSync(dirname(databasePath), { recursive: true });
    database = new DatabaseSync(databasePath);
    database.exec("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;");
    database.exec(`
      CREATE TABLE IF NOT EXISTS categories (id INTEGER PRIMARY KEY AUTOINCREMENT, slug TEXT NOT NULL UNIQUE, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
      CREATE TABLE IF NOT EXISTS users (id INTEGER PRIMARY KEY AUTOINCREMENT, username TEXT NOT NULL UNIQUE, email TEXT NOT NULL UNIQUE, password_hash TEXT NOT NULL, role TEXT NOT NULL DEFAULT 'member' CHECK(role IN ('member','moderator','admin')), status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','suspended')), created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, last_login_at TEXT);
      CREATE TABLE IF NOT EXISTS sessions (token_hash TEXT PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE, expires_at TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
      CREATE TABLE IF NOT EXISTS topics (id INTEGER PRIMARY KEY AUTOINCREMENT, category_id INTEGER NOT NULL REFERENCES categories(id), title TEXT NOT NULL CHECK(length(title) BETWEEN 3 AND 160), slug TEXT NOT NULL UNIQUE, body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 10000), author_name TEXT NOT NULL CHECK(length(author_name) BETWEEN 2 AND 80), author_id INTEGER REFERENCES users(id) ON DELETE SET NULL, status TEXT NOT NULL DEFAULT 'open' CHECK(status IN ('open','closed','archived')), is_pinned INTEGER NOT NULL DEFAULT 0, is_locked INTEGER NOT NULL DEFAULT 0, views INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, last_activity_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
      CREATE TABLE IF NOT EXISTS replies (id INTEGER PRIMARY KEY AUTOINCREMENT, topic_id INTEGER NOT NULL REFERENCES topics(id) ON DELETE CASCADE, body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 10000), author_name TEXT NOT NULL CHECK(length(author_name) BETWEEN 2 AND 80), author_id INTEGER REFERENCES users(id) ON DELETE SET NULL, is_deleted INTEGER NOT NULL DEFAULT 0, edited_at TEXT, created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
      CREATE TABLE IF NOT EXISTS reports (id INTEGER PRIMARY KEY AUTOINCREMENT, topic_id INTEGER REFERENCES topics(id) ON DELETE CASCADE, reply_id INTEGER REFERENCES replies(id) ON DELETE CASCADE, reporter_id INTEGER REFERENCES users(id) ON DELETE SET NULL, reason TEXT NOT NULL CHECK(length(reason) BETWEEN 5 AND 1000), status TEXT NOT NULL DEFAULT 'open' CHECK(status IN ('open','resolved','dismissed')), created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, resolved_at TEXT);
      CREATE INDEX IF NOT EXISTS topics_activity_idx ON topics(is_pinned DESC, last_activity_at DESC);
      CREATE INDEX IF NOT EXISTS replies_topic_idx ON replies(topic_id, created_at);
      CREATE INDEX IF NOT EXISTS sessions_user_idx ON sessions(user_id);
      CREATE INDEX IF NOT EXISTS reports_status_idx ON reports(status, created_at);
    `);
    migrateLegacyColumns();
    const count = database.prepare("SELECT COUNT(*) AS count FROM categories").get() as { count: number };
    if (count.count === 0) {
      const insert = database.prepare("INSERT INTO categories (slug, name, description) VALUES (?, ?, ?)");
      insert.run("annonces", "Annonces", "Les nouvelles et annonces de KmerHosting.");
      insert.run("entraide", "Entraide", "Posez vos questions et échangez avec la communauté.");
      insert.run("hebergement", "Hébergement", "Hébergement web, domaines, emails et serveurs.");
    }
    bootstrapAdmin();
  }
  return database;
}

function migrateLegacyColumns() {
  const db = database!;
  const columns = (table: string) => new Set((db.prepare(`PRAGMA table_info(${table})`).all() as Array<{ name: string }>).map((column) => column.name));
  const topics = columns("topics");
  for (const [name, sql] of [["author_id", "ALTER TABLE topics ADD COLUMN author_id INTEGER"], ["status", "ALTER TABLE topics ADD COLUMN status TEXT NOT NULL DEFAULT 'open'"], ["is_pinned", "ALTER TABLE topics ADD COLUMN is_pinned INTEGER NOT NULL DEFAULT 0"], ["is_locked", "ALTER TABLE topics ADD COLUMN is_locked INTEGER NOT NULL DEFAULT 0"], ["views", "ALTER TABLE topics ADD COLUMN views INTEGER NOT NULL DEFAULT 0"], ["updated_at", "ALTER TABLE topics ADD COLUMN updated_at TEXT"]] as const) if (!topics.has(name)) db.exec(sql);
  db.prepare("UPDATE topics SET updated_at = COALESCE(updated_at, created_at)").run();
  const replies = columns("replies");
  for (const [name, sql] of [["author_id", "ALTER TABLE replies ADD COLUMN author_id INTEGER"], ["is_deleted", "ALTER TABLE replies ADD COLUMN is_deleted INTEGER NOT NULL DEFAULT 0"], ["edited_at", "ALTER TABLE replies ADD COLUMN edited_at TEXT"]] as const) if (!replies.has(name)) db.exec(sql);
}

function bootstrapAdmin() {
  const email = process.env.FORUM_ADMIN_EMAIL?.trim().toLowerCase();
  const password = process.env.FORUM_ADMIN_PASSWORD;
  const username = clean(process.env.FORUM_ADMIN_USERNAME || "moderator", 30).toLowerCase().replace(/[^a-z0-9_-]/g, "-");
  if (!email || !password || password.length < 10) return;
  const db = database!;
  const existing = db.prepare("SELECT id FROM users WHERE email = ?").get(email) as { id: number } | undefined;
  if (existing) { db.prepare("UPDATE users SET role = 'admin', status = 'active' WHERE id = ?").run(existing.id); return; }
  db.prepare("INSERT INTO users (username, email, password_hash, role) VALUES (?, ?, ?, 'admin')").run(username || "moderator", email, bcrypt.hashSync(password, 12));
}

function clean(value: unknown, max: number) { return String(value ?? "").trim().slice(0, max); }
function hashToken(token: string) { return createHash("sha256").update(token).digest("hex"); }

export function listCategories(): Category[] { return getDatabase().prepare("SELECT id, slug, name, description FROM categories ORDER BY id").all() as unknown as Category[]; }

export function listTopics(category?: string, search?: string, page = 1) {
  const db = getDatabase(); const size = 20; const offset = (Math.max(1, page) - 1) * size; const term = clean(search, 80);
  const filters: string[] = []; const params: (string | number)[] = [];
  if (category) { filters.push("c.slug = ?"); params.push(category); }
  if (term) { filters.push("(t.title LIKE ? OR t.body LIKE ?)"); params.push(`%${term}%`, `%${term}%`); }
  const where = filters.length ? `WHERE ${filters.join(" AND ")}` : "";
  const rows = db.prepare(`SELECT t.id, t.title, t.slug, t.author_name, t.category_id, c.name AS category_name, COUNT(r.id) AS reply_count, t.views, t.is_pinned, t.is_locked, t.status, t.created_at, t.last_activity_at FROM topics t JOIN categories c ON c.id = t.category_id LEFT JOIN replies r ON r.topic_id = t.id AND r.is_deleted = 0 ${where} GROUP BY t.id ORDER BY t.is_pinned DESC, t.last_activity_at DESC, t.id DESC LIMIT ? OFFSET ?`).all(...params, size, offset) as unknown as Topic[];
  const totalRow = db.prepare(`SELECT COUNT(*) AS count FROM topics t JOIN categories c ON c.id = t.category_id ${where}`).get(...params) as { count: number };
  return { topics: rows, meta: { page: Math.max(1, page), pageSize: size, total: totalRow.count, pageCount: Math.max(1, Math.ceil(totalRow.count / size)) } };
}

export function getTopic(id: number) {
  const db = getDatabase(); db.prepare("UPDATE topics SET views = views + 1 WHERE id = ?").run(id);
  const topic = db.prepare("SELECT t.id, t.title, t.slug, t.body, t.author_name, t.author_id, t.status, t.is_pinned, t.is_locked, t.views, t.created_at, t.last_activity_at, c.name AS category_name, c.slug AS category_slug FROM topics t JOIN categories c ON c.id = t.category_id WHERE t.id = ?").get(id) as Record<string, unknown> | undefined;
  if (!topic) return undefined;
  const replies = db.prepare("SELECT id, body, author_name, author_id, is_deleted, edited_at, created_at FROM replies WHERE topic_id = ? ORDER BY created_at, id").all(id).map((reply) => { const row = reply as Record<string, unknown>; return row.is_deleted ? { ...row, body: "Ce message a été supprimé par la modération." } : row; });
  return { topic, replies };
}

export function createUser(input: { username: unknown; email: unknown; password: unknown }) {
  const username = clean(input.username, 30); const email = clean(input.email, 160).toLowerCase(); const password = String(input.password ?? "");
  if (!/^[a-zA-Z0-9][a-zA-Z0-9 _-]{2,29}$/.test(username)) throw new Error("Nom d'utilisateur invalide (3 à 30 caractères).");
  if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) throw new Error("Adresse email invalide.");
  if (password.length < 10) throw new Error("Le mot de passe doit contenir au moins 10 caractères.");
  const db = getDatabase(); try { const result = db.prepare("INSERT INTO users (username, email, password_hash) VALUES (?, ?, ?)").run(username, email, bcrypt.hashSync(password, 12)); return Number(result.lastInsertRowid); } catch { throw new Error("Ce nom d'utilisateur ou email est déjà utilisé."); }
}

export function authenticate(emailInput: unknown, passwordInput: unknown) {
  const email = clean(emailInput, 160).toLowerCase(); const password = String(passwordInput ?? ""); const db = getDatabase();
  const row = db.prepare("SELECT id, username, email, password_hash, role, status, created_at FROM users WHERE email = ?").get(email) as (User & { password_hash: string }) | undefined;
  if (!row || row.status !== "active" || !bcrypt.compareSync(password, row.password_hash)) return undefined;
  db.prepare("UPDATE users SET last_login_at = CURRENT_TIMESTAMP WHERE id = ?").run(row.id); return publicUser(row);
}

function publicUser(row: User) { return { id: row.id, username: row.username, email: row.email, role: row.role, status: row.status, created_at: row.created_at }; }
export function createSession(userId: number) { const token = randomBytes(32).toString("hex"); const expires = new Date(Date.now() + 1000 * 60 * 60 * 24 * 30).toISOString(); getDatabase().prepare("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?, ?, ?)").run(hashToken(token), userId, expires); return token; }
export function getUserBySession(token: string | undefined) { if (!token) return undefined; const db = getDatabase(); const row = db.prepare("SELECT u.id, u.username, u.email, u.role, u.status, u.created_at FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = ? AND s.expires_at > CURRENT_TIMESTAMP").get(hashToken(token)) as User | undefined; return row && row.status === "active" ? publicUser(row) : undefined; }
export function deleteSession(token: string | undefined) { if (token) getDatabase().prepare("DELETE FROM sessions WHERE token_hash = ?").run(hashToken(token)); }

export function createTopic(input: { categoryId: number; title: unknown; body: unknown; authorName: string; authorId: number }) {
  const title = clean(input.title, 160); const body = clean(input.body, 10000); if (title.length < 3 || body.length < 1) throw new Error("Titre et message valides requis.");
  const db = getDatabase(); if (!db.prepare("SELECT id FROM categories WHERE id = ?").get(input.categoryId)) throw new Error("Catégorie introuvable.");
  const slug = `${title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 80) || "discussion"}-${Date.now()}`;
  const result = db.prepare("INSERT INTO topics (category_id, title, slug, body, author_name, author_id) VALUES (?, ?, ?, ?, ?, ?)").run(input.categoryId, title, slug, body, input.authorName, input.authorId); return Number(result.lastInsertRowid);
}

export function createReply(topicId: number, input: { body: unknown; authorName: string; authorId: number }) {
  const body = clean(input.body, 10000); if (!body) throw new Error("Message valide requis."); const db = getDatabase(); const topic = db.prepare("SELECT id, is_locked, status FROM topics WHERE id = ?").get(topicId) as { id: number; is_locked: number; status: string } | undefined; if (!topic) throw new Error("Discussion introuvable."); if (topic.is_locked || topic.status !== "open") throw new Error("Cette discussion est fermée aux nouvelles réponses.");
  const result = db.prepare("INSERT INTO replies (topic_id, body, author_name, author_id) VALUES (?, ?, ?, ?)").run(topicId, body, input.authorName, input.authorId); db.prepare("UPDATE topics SET last_activity_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP WHERE id = ?").run(topicId); return Number(result.lastInsertRowid);
}

export function moderateTopic(id: number, changes: { status?: string; isPinned?: boolean; isLocked?: boolean }) { const db = getDatabase(); const current = db.prepare("SELECT id FROM topics WHERE id = ?").get(id); if (!current) throw new Error("Discussion introuvable."); db.prepare("UPDATE topics SET status = COALESCE(?, status), is_pinned = COALESCE(?, is_pinned), is_locked = COALESCE(?, is_locked), updated_at = CURRENT_TIMESTAMP WHERE id = ?").run(changes.status || null, changes.isPinned === undefined ? null : changes.isPinned ? 1 : 0, changes.isLocked === undefined ? null : changes.isLocked ? 1 : 0, id); }
export function deleteTopic(id: number) { getDatabase().prepare("DELETE FROM topics WHERE id = ?").run(id); }
export function listUsers() { return getDatabase().prepare("SELECT id, username, email, role, status, created_at, last_login_at FROM users ORDER BY created_at DESC").all(); }
export function moderateUser(id: number, changes: { role?: Role; status?: "active" | "suspended" }) { getDatabase().prepare("UPDATE users SET role = COALESCE(?, role), status = COALESCE(?, status), updated_at = CURRENT_TIMESTAMP WHERE id = ?").run(changes.role || null, changes.status || null, id); }
export function createReport(input: { topicId?: number; replyId?: number; reporterId: number; reason: unknown }) { const reason = clean(input.reason, 1000); if (reason.length < 5) throw new Error("Décrivez le motif du signalement."); const result = getDatabase().prepare("INSERT INTO reports (topic_id, reply_id, reporter_id, reason) VALUES (?, ?, ?, ?)").run(input.topicId || null, input.replyId || null, input.reporterId, reason); return Number(result.lastInsertRowid); }
export function listReports() { return getDatabase().prepare("SELECT r.id, r.reason, r.status, r.created_at, r.topic_id, r.reply_id, u.username AS reporter_name FROM reports r LEFT JOIN users u ON u.id = r.reporter_id ORDER BY CASE r.status WHEN 'open' THEN 0 ELSE 1 END, r.created_at DESC").all(); }
export function resolveReport(id: number, status: "resolved" | "dismissed") { getDatabase().prepare("UPDATE reports SET status = ?, resolved_at = CURRENT_TIMESTAMP WHERE id = ?").run(status, id); }
