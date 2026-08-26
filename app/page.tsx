"use client";

import Link from "next/link";
import { useEffect, useState } from "react";

type Category = { id:number; slug:string; name:string; description:string };
type Topic = { id:number; title:string; author_name:string; category_name:string; reply_count:number; last_activity_at:string };

export default function Home() {
  const [categories, setCategories] = useState<Category[]>([]);
  const [topics, setTopics] = useState<Topic[]>([]);
  useEffect(() => { Promise.all([fetch("/api/categories").then(r=>r.json()), fetch("/api/topics").then(r=>r.json())]).then(([c,t]) => { setCategories(c.categories ?? []); setTopics(t.topics ?? []); }); }, []);
  return <><header className="topbar"><div className="shell"><Link className="brand" href="/">Kmer<span>Hosting</span> Communauté</Link><Link className="toplink" href="/topics/new">Nouvelle discussion</Link></div></header><section className="hero"><div className="shell"><h1>Le forum KmerHosting</h1><p>Échangez avec la communauté, trouvez de l’aide et partagez vos expériences d’hébergement.</p></div></section><main className="shell content"><div className="grid"><aside className="card categories"><h2>Catégories</h2>{categories.map(c=><Link className="category" href={`/?category=${c.slug}`} key={c.id}><strong>{c.name}</strong><small>{c.description}</small></Link>)}</aside><section className="card topics"><div className="sectionhead"><h2>Discussions récentes</h2><Link className="button" href="/topics/new">Démarrer</Link></div>{topics.length ? topics.map(t=><Link className="topic" href={`/topics/${t.id}`} key={t.id}><h3>{t.title}</h3><div className="meta">{t.category_name} · par {t.author_name} · {t.reply_count} réponse{t.reply_count === 1 ? "" : "s"}</div></Link>) : <div className="empty">Aucune discussion pour le moment. Soyez le premier à écrire !</div>}</section></div></main></>;
}
