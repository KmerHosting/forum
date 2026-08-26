import { mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { DatabaseSync } from "node:sqlite";

type Category = { id: number; slug: string; name: string; description: string };
type Topic = {
  id: number;
  title: string;
  slug: string;
  author_name: string;
  category_id: number;
  category_name: string;
  reply_count: number;
  created_at: string;
  last_activity_at: string;
};

const defaultPath = join(process.cwd(), "data", "forum.sqlite");
const databasePath = process.env.FORUM_DATABASE_PATH || defaultPath;
let database: DatabaseSync | undefined;

function getDatabase() {
  if (!database) {
    mkdirSync(dirname(databasePath), { recursive: true });
    database = new DatabaseSync(databasePath);
    database.exec("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;");
    database.exec(`
      CREATE TABLE IF NOT EXISTS categories (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        slug TEXT NOT NULL UNIQUE,
        name TEXT NOT NULL,
        description TEXT NOT NULL DEFAULT '',
        created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
      );
      CREATE TABLE IF NOT EXISTS topics (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        category_id INTEGER NOT NULL REFERENCES categories(id),
        title TEXT NOT NULL CHECK(length(title) BETWEEN 3 AND 160),
        slug TEXT NOT NULL UNIQUE,
        body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 10000),
        author_name TEXT NOT NULL CHECK(length(author_name) BETWEEN 2 AND 80),
        created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
        last_activity_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
      );
      CREATE TABLE IF NOT EXISTS replies (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        topic_id INTEGER NOT NULL REFERENCES topics(id) ON DELETE CASCADE,
        body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 10000),
        author_name TEXT NOT NULL CHECK(length(author_name) BETWEEN 2 AND 80),
        created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
      );
      CREATE INDEX IF NOT EXISTS topics_activity_idx ON topics(last_activity_at DESC);
      CREATE INDEX IF NOT EXISTS replies_topic_idx ON replies(topic_id, created_at);
    `);
    const count = database.prepare("SELECT COUNT(*) AS count FROM categories").get() as { count: number };
    if (count.count === 0) {
      const insert = database.prepare("INSERT INTO categories (slug, name, description) VALUES (?, ?, ?)");
      insert.run("annonces", "Annonces", "Les nouvelles et annonces de KmerHosting.");
      insert.run("entraide", "Entraide", "Posez vos questions et échangez avec la communauté.");
      insert.run("hebergement", "Hébergement", "Hébergement web, domaines, emails et serveurs.");
    }
  }
  return database;
}

export function listCategories(): Category[] {
  return getDatabase().prepare("SELECT id, slug, name, description FROM categories ORDER BY id").all() as unknown as Category[];
}

export function listTopics(category?: string): Topic[] {
  const db = getDatabase();
  const query = `
    SELECT t.id, t.title, t.slug, t.author_name, t.category_id,
      c.name AS category_name, COUNT(r.id) AS reply_count,
      t.created_at, t.last_activity_at
    FROM topics t
    JOIN categories c ON c.id = t.category_id
    LEFT JOIN replies r ON r.topic_id = t.id
    ${category ? "WHERE c.slug = ?" : ""}
    GROUP BY t.id
    ORDER BY t.last_activity_at DESC, t.id DESC
    LIMIT 100`;
  return (category ? db.prepare(query).all(category) : db.prepare(query).all()) as unknown as Topic[];
}

export function getTopic(id: number) {
  const db = getDatabase();
  const topic = db.prepare(`
    SELECT t.id, t.title, t.slug, t.body, t.author_name, t.created_at, t.last_activity_at,
      c.name AS category_name, c.slug AS category_slug
    FROM topics t JOIN categories c ON c.id = t.category_id WHERE t.id = ?`).get(id) as Record<string, unknown> | undefined;
  if (!topic) return undefined;
  const replies = db.prepare("SELECT id, body, author_name, created_at FROM replies WHERE topic_id = ? ORDER BY created_at, id").all(id);
  return { topic, replies };
}

function clean(value: unknown, max: number) {
  return String(value ?? "").trim().slice(0, max);
}

export function createTopic(input: { categoryId: number; title: unknown; body: unknown; authorName: unknown }) {
  const title = clean(input.title, 160);
  const body = clean(input.body, 10000);
  const authorName = clean(input.authorName, 80);
  if (title.length < 3 || body.length < 1 || authorName.length < 2) throw new Error("Titre, message et nom valides requis.");
  const db = getDatabase();
  const category = db.prepare("SELECT id FROM categories WHERE id = ?").get(input.categoryId);
  if (!category) throw new Error("Catégorie introuvable.");
  const slug = `${title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 80) || "discussion"}-${Date.now()}`;
  const result = db.prepare("INSERT INTO topics (category_id, title, slug, body, author_name) VALUES (?, ?, ?, ?, ?)").run(input.categoryId, title, slug, body, authorName);
  return Number(result.lastInsertRowid);
}

export function createReply(topicId: number, input: { body: unknown; authorName: unknown }) {
  const body = clean(input.body, 10000);
  const authorName = clean(input.authorName, 80);
  if (body.length < 1 || authorName.length < 2) throw new Error("Message et nom valides requis.");
  const db = getDatabase();
  const topic = db.prepare("SELECT id FROM topics WHERE id = ?").get(topicId);
  if (!topic) throw new Error("Discussion introuvable.");
  const result = db.prepare("INSERT INTO replies (topic_id, body, author_name) VALUES (?, ?, ?)").run(topicId, body, authorName);
  db.prepare("UPDATE topics SET last_activity_at = CURRENT_TIMESTAMP WHERE id = ?").run(topicId);
  return Number(result.lastInsertRowid);
}
