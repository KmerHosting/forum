"use client";

import Link from "next/link";
import { FormEvent, useEffect, useState } from "react";
import { useRouter } from "next/navigation";

export default function NewTopic() {
  const router = useRouter();
  const [categories, setCategories] = useState<{id:number;name:string}[]>([]);
  const [error, setError] = useState("");
  useEffect(() => { fetch("/api/categories").then(r=>r.json()).then(d=>setCategories(d.categories ?? [])); }, []);
  async function submit(event: FormEvent<HTMLFormElement>) { event.preventDefault(); setError(""); const data = Object.fromEntries(new FormData(event.currentTarget)); const response = await fetch("/api/topics", { method:"POST", headers:{"content-type":"application/json"}, body:JSON.stringify({ categoryId:Number(data.categoryId), title:data.title, body:data.body, authorName:data.authorName }) }); const result = await response.json(); if (!response.ok) { setError(result.error ?? "Impossible de publier."); return; } router.push(`/topics/${result.id}`); }
  return <><header className="topbar"><div className="shell"><Link className="brand" href="/">Kmer<span>Hosting</span> Communauté</Link></div></header><main className="shell"><form className="card formwrap" onSubmit={submit}><Link className="back" href="/">← Retour au forum</Link><h1>Nouvelle discussion</h1><label htmlFor="authorName">Votre nom</label><input id="authorName" name="authorName" minLength={2} maxLength={80} required placeholder="Ex. Marie" /><label htmlFor="categoryId">Catégorie</label><select id="categoryId" name="categoryId" required defaultValue=""> <option value="" disabled>Choisir une catégorie</option>{categories.map(c=><option value={c.id} key={c.id}>{c.name}</option>)}</select><label htmlFor="title">Titre</label><input id="title" name="title" minLength={3} maxLength={160} required placeholder="De quoi voulez-vous parler ?" /><label htmlFor="body">Message</label><textarea id="body" name="body" maxLength={10000} required placeholder="Écrivez votre message…" /><div className="formactions"><Link className="back" href="/">Annuler</Link><button className="button" type="submit">Publier</button></div>{error && <p className="error">{error}</p>}</form></main></>;
}
