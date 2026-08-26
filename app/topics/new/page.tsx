"use client";

import Link from "next/link";
import { FormEvent, useEffect, useState } from "react";
import { useRouter } from "next/navigation";

type Category = { id: number; name: string };

export default function NewTopic() {
  const router = useRouter();
  const [categories, setCategories] = useState<Category[]>([]);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    fetch("/api/categories", { cache: "no-store" }).then(async (response) => { if (!response.ok) throw new Error("Impossible de charger les catégories."); return response.json(); }).then((data) => setCategories(data.categories ?? [])).catch((reason: unknown) => setError(reason instanceof Error ? reason.message : "Impossible de charger les catégories.")).finally(() => setLoading(false));
  }, []);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault(); setError(""); setSubmitting(true);
    const form = event.currentTarget;
    const data = Object.fromEntries(new FormData(form));
    try {
      const response = await fetch("/api/topics", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ categoryId: Number(data.categoryId), title: data.title, body: data.body, authorName: data.authorName }) });
      const result = await response.json();
      if (!response.ok) throw new Error(result.error ?? "Impossible de publier.");
      router.push(`/topics/${result.id}`);
    } catch (reason: unknown) { setError(reason instanceof Error ? reason.message : "Impossible de publier."); setSubmitting(false); }
  }

  return <>
    <a className="skip-link" href="#main-content">Aller au contenu</a>
    <header className="topbar"><div className="shell"><Link className="brand" href="/" aria-label="Accueil de la communauté KmerHosting">Kmer<span>Hosting</span> Communauté</Link><Link className="toplink" href="/">Forum</Link></div></header>
    <main id="main-content" className="shell content"><form className="card formwrap" onSubmit={submit}><Link className="back" href="/">← Retour au forum</Link><p className="eyebrow">PARTAGER AVEC LA COMMUNAUTÉ</p><h1>Nouvelle discussion</h1><p className="meta">Donnez un titre clair et assez de contexte pour obtenir une réponse utile.</p><label htmlFor="authorName">Votre nom</label><input id="authorName" name="authorName" minLength={2} maxLength={80} required autoComplete="name" placeholder="Ex. Marie" /><label htmlFor="categoryId">Catégorie</label><select id="categoryId" name="categoryId" required defaultValue="" disabled={loading || !categories.length}><option value="" disabled>{loading ? "Chargement…" : "Choisir une catégorie"}</option>{categories.map((category) => <option value={category.id} key={category.id}>{category.name}</option>)}</select><label htmlFor="title">Titre</label><input id="title" name="title" minLength={3} maxLength={160} required placeholder="De quoi voulez-vous parler ?" /><label htmlFor="body">Message</label><textarea id="body" name="body" maxLength={10000} required placeholder="Décrivez votre question ou partagez votre expérience…" /><div className="formactions"><Link className="back" href="/">Annuler</Link><button className="button" type="submit" disabled={submitting || loading || !categories.length}>{submitting ? "Publication…" : "Publier"}</button></div>{error && <p className="error" role="alert">{error}</p>}</form></main>
    <footer className="footer"><div className="shell"><span>© {new Date().getFullYear()} KmerHosting</span><a href="https://kmerhosting.com">Retour à KmerHosting</a></div></footer>
  </>;
}
