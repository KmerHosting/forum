"use client";

import Link from "next/link";
import { FormEvent, useCallback, useEffect, useState } from "react";
import { useParams, useRouter } from "next/navigation";
import { Tag } from "@carbon/react";
import SiteFooter from "../../components/SiteFooter";
import AuthLinks from "../../components/AuthLinks";

type Post = { id: number; body: string; author_name: string; created_at: string };
type Topic = { id: number; title: string; body: string; author_name: string; category_name: string; created_at: string; views: number; is_locked: number; status: string };
type User = { username: string };

function formatDate(value: string) {
  const normalized = value.includes("T") ? value : value.replace(" ", "T");
  const date = new Date(normalized.endsWith("Z") ? normalized : `${normalized}Z`);
  return Number.isNaN(date.getTime()) ? value : new Intl.DateTimeFormat("fr-FR", { dateStyle: "medium", timeStyle: "short" }).format(date);
}

export default function TopicPage() {
  const params = useParams<{ id: string }>();
  const router = useRouter();
  const [topic, setTopic] = useState<Topic>();
  const [replies, setReplies] = useState<Post[]>([]);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [user, setUser] = useState<User | null>(null);

  const loadTopic = useCallback(async () => {
    setLoading(true); setError("");
    try {
      const response = await fetch(`/api/topics/${params.id}`, { cache: "no-store" });
      const data = await response.json();
      if (!response.ok) throw new Error(data.error ?? "Discussion introuvable.");
      setTopic(data.topic); setReplies(data.replies ?? []);
    } catch (reason: unknown) { setError(reason instanceof Error ? reason.message : "Impossible de charger la discussion."); }
    finally { setLoading(false); }
  }, [params.id]);

  useEffect(() => { void loadTopic(); }, [loadTopic]);
  useEffect(() => { fetch("/api/auth/me", { cache: "no-store" }).then((response) => response.json()).then((data) => setUser(data.user ?? null)).catch(() => undefined); }, []);

  async function reply(event: FormEvent<HTMLFormElement>) {
    event.preventDefault(); setError(""); setSubmitting(true);
    const form = event.currentTarget;
    const data = Object.fromEntries(new FormData(form));
    try {
      const response = await fetch(`/api/topics/${params.id}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(data) });
      const result = await response.json();
      if (!response.ok) throw new Error(result.error ?? "Impossible de répondre.");
      form.reset(); await loadTopic(); router.refresh();
    } catch (reason: unknown) { setError(reason instanceof Error ? reason.message : "Impossible de répondre."); }
    finally { setSubmitting(false); }
  }
  async function report(target: { topicId?: number; replyId?: number }) {
    const reason = window.prompt("Pourquoi signalez-vous ce contenu ?");
    if (!reason) return;
    const response = await fetch("/api/reports", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ ...target, reason }) });
    const result = await response.json();
    window.alert(response.ok ? "Merci, le signalement a été transmis." : (result.error ?? "Signalement impossible."));
  }

  return <>
    <a className="skip-link" href="#main-content">Aller au contenu</a>
    <header className="topbar"><div className="shell"><Link className="brand" href="/" aria-label="Accueil de la communauté KmerHosting">Kmer<span>Hosting</span> Communauté</Link><div className="top-actions"><AuthLinks /><Link className="toplink" href="/topics/new">Nouvelle discussion <span aria-hidden="true">+</span></Link></div></div></header>
    <main id="main-content" className="shell content">
      <Link className="back" href="/">← Retour au forum</Link>
      {loading ? <div className="card post" aria-live="polite" aria-busy="true">Chargement de la discussion…</div> : error && !topic ? <div className="card empty error-state" role="alert"><strong>{error}</strong><button className="button" type="button" onClick={() => void loadTopic()}>Réessayer</button></div> : topic ? <><p><Tag type="blue">{topic.category_name}</Tag></p><h1>{topic.title}</h1><p className="meta">Lancée par {topic.author_name} · {formatDate(topic.created_at)} · {topic.views} vues <button className="report-link" type="button" onClick={() => void report({ topicId: topic.id })}>Signaler</button></p><article className="card post"><div className="posthead"><strong>{topic.author_name}</strong><time dateTime={topic.created_at}>{formatDate(topic.created_at)}</time></div><div className="postbody">{topic.body}</div></article>{replies.map((post) => <article className="card post" key={post.id}><div className="posthead"><strong>{post.author_name}</strong><span><time dateTime={post.created_at}>{formatDate(post.created_at)}</time>{user && <button className="report-link" type="button" onClick={() => void report({ replyId: post.id })}>Signaler</button>}</span></div><div className="postbody">{post.body}</div></article>)}{user ? <form className="card formwrap" onSubmit={reply}><h2>Répondre</h2><p className="meta">Connecté en tant que <strong>{user.username}</strong>.</p><label htmlFor="body">Message</label><textarea id="body" name="body" required maxLength={10000} placeholder="Partagez une réponse utile…" disabled={!!topic.is_locked || topic.status !== "open"}/><div className="formactions"><span className="meta">{topic.is_locked || topic.status !== "open" ? "Cette discussion est fermée." : "Soyez respectueux et précis."}</span><button className="button" type="submit" disabled={submitting || !!topic.is_locked || topic.status !== "open"}>{submitting ? "Envoi…" : "Répondre"}</button></div>{error && <p className="error" role="alert">{error}</p>}</form> : <div className="card empty auth-required"><strong>Connectez-vous pour répondre</strong><span>La lecture est publique, la participation est réservée aux membres.</span><Link className="button" href="/login">Se connecter</Link><Link className="back" href="/register">Créer un compte</Link></div>}</> : null}
    </main>
    <SiteFooter />
  </>;
}
