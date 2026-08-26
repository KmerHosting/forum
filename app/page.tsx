"use client";

import Link from "next/link";
import { Suspense, useEffect, useMemo, useState } from "react";
import { useSearchParams } from "next/navigation";
import { Tag } from "@carbon/react";
import SiteFooter from "./components/SiteFooter";
import AuthLinks from "./components/AuthLinks";

type Category = { id: number; slug: string; name: string; description: string };
type Topic = { id: number; title: string; author_name: string; category_name: string; reply_count: number; last_activity_at: string; is_pinned: number; is_locked: number; status: string };

function formatDate(value: string) {
  const normalized = value.includes("T") ? value : value.replace(" ", "T");
  const date = new Date(normalized.endsWith("Z") ? normalized : `${normalized}Z`);
  return Number.isNaN(date.getTime()) ? value : new Intl.DateTimeFormat("fr-FR", { day: "numeric", month: "short", year: "numeric" }).format(date);
}

function HomeContent() {
  const searchParams = useSearchParams();
  const selectedCategory = searchParams.get("category") ?? "";
  const search = searchParams.get("q") ?? "";
  const [categories, setCategories] = useState<Category[]>([]);
  const [topics, setTopics] = useState<Topic[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError("");
    const query = new URLSearchParams(); if (selectedCategory) query.set("category", selectedCategory); if (search) query.set("q", search); const topicUrl = query.toString() ? `/api/topics?${query}` : "/api/topics";
    Promise.all([fetch("/api/categories"), fetch(topicUrl)])
      .then(async ([categoriesResponse, topicsResponse]) => {
        if (!categoriesResponse.ok || !topicsResponse.ok) throw new Error("Impossible de charger le forum.");
        const [categoriesPayload, topicsPayload] = await Promise.all([categoriesResponse.json(), topicsResponse.json()]);
        if (!cancelled) { setCategories(categoriesPayload.categories ?? []); setTopics(topicsPayload.topics ?? []); }
      })
      .catch((reason: unknown) => { if (!cancelled) setError(reason instanceof Error ? reason.message : "Impossible de charger le forum."); })
      .finally(() => { if (!cancelled) setLoading(false); });
    return () => { cancelled = true; };
  }, [selectedCategory, search]);

  const selectedName = useMemo(() => categories.find((category) => category.slug === selectedCategory)?.name, [categories, selectedCategory]);

  return <>
    <a className="skip-link" href="#main-content">Aller au contenu</a>
    <header className="topbar"><div className="shell"><Link className="brand" href="/" aria-label="Accueil de la communauté KmerHosting">Kmer<span>Hosting</span> Communauté</Link><div className="top-actions"><AuthLinks /><Link className="toplink" href="/topics/new">Nouvelle discussion <span aria-hidden="true">+</span></Link></div></div></header>
    <section className="hero"><div className="shell"><p className="eyebrow">COMMUNAUTÉ KMERHOSTING</p><h1>Le forum KmerHosting</h1><p>Échangez avec la communauté, trouvez de l’aide et partagez vos expériences d’hébergement.</p></div></section>
    <main id="main-content" className="shell content">
      <div className="grid">
        <aside className="card categories" aria-label="Catégories du forum"><div className="category-heading"><h2>Catégories</h2><Link className={!selectedCategory ? "category-active" : ""} href="/">Toutes</Link></div>{categories.map((category) => <Link className={`category ${selectedCategory === category.slug ? "category-active" : ""}`} href={`/?category=${encodeURIComponent(category.slug)}`} aria-current={selectedCategory === category.slug ? "page" : undefined} key={category.id}><strong>{category.name}</strong><small>{category.description}</small></Link>)}</aside>
        <section className="card topics" aria-labelledby="topics-heading">
          <div className="sectionhead"><div><p className="eyebrow">{selectedName ? `CATÉGORIE · ${selectedName}` : "ACTIVITÉ RÉCENTE"}</p><h2 id="topics-heading">{selectedName || "Discussions récentes"}</h2></div><Link className="button" href="/topics/new">Démarrer</Link></div>
          <form className="forum-search" role="search" action="/"><label htmlFor="forum-search-input">Rechercher dans le forum</label>{selectedCategory && <input type="hidden" name="category" value={selectedCategory} />}<div><input id="forum-search-input" name="q" defaultValue={search} placeholder="DNS, VPS, email…"/><button className="button" type="submit">Rechercher</button></div></form>
          {loading ? <div className="loading-list" aria-live="polite" aria-busy="true"><span /><span /><span /></div> : error ? <div className="empty error-state" role="alert"><strong>Le forum est temporairement indisponible.</strong><span>{error}</span><button className="button" type="button" onClick={() => window.location.reload()}>Réessayer</button></div> : topics.length ? <div className="topic-list">{topics.map((topic) => <Link className="topic" href={`/topics/${topic.id}`} key={topic.id}><div><h3>{topic.is_pinned ? "📌 " : ""}{topic.title}</h3><div className="meta"><Tag type="blue" size="sm">{topic.category_name}</Tag>{topic.is_locked ? <Tag type="cool-gray" size="sm">Fermée</Tag> : null}<span> par {topic.author_name}</span></div></div><div className="topic-side"><span>{topic.reply_count} réponse{topic.reply_count === 1 ? "" : "s"}</span><time dateTime={topic.last_activity_at}>{formatDate(topic.last_activity_at)}</time></div></Link>)}</div> : <div className="empty"><strong>Aucune discussion dans cette catégorie.</strong><span>Soyez le premier à lancer la conversation.</span><Link className="button" href="/topics/new">Créer une discussion</Link></div>}
        </section>
      </div>
    </main>
    <SiteFooter />
  </>;
}

export default function Home() {
  return <Suspense fallback={<main className="shell content"><div className="card topics loading-list" aria-live="polite" aria-busy="true"><span /><span /><span /></div></main>}><HomeContent /></Suspense>;
}
