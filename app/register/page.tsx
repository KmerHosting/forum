"use client";

import Link from "next/link";
import { FormEvent, useState } from "react";
import { useRouter } from "next/navigation";
import SiteFooter from "../components/SiteFooter";

export default function RegisterPage() {
  const router = useRouter(); const [error, setError] = useState(""); const [loading, setLoading] = useState(false);
  async function submit(event: FormEvent<HTMLFormElement>) { event.preventDefault(); setLoading(true); setError(""); const form = event.currentTarget; const data = Object.fromEntries(new FormData(form)); const response = await fetch("/api/auth/register", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(data) }); const result = await response.json(); if (!response.ok) { setError(result.error ?? "Inscription impossible."); setLoading(false); return; } router.push("/"); router.refresh(); }
  return <><a className="skip-link" href="#main-content">Aller au contenu</a><header className="topbar"><div className="shell"><Link className="brand" href="/">Kmer<span>Hosting</span> Communauté</Link><Link className="toplink" href="/login">Se connecter</Link></div></header><main id="main-content" className="shell content"><form className="card formwrap auth-form" onSubmit={submit}><Link className="back" href="/">← Retour au forum</Link><p className="eyebrow">REJOINDRE LA COMMUNAUTÉ</p><h1>Créer un compte</h1><p className="meta">Un compte permet de suivre vos discussions et de participer proprement.</p><label htmlFor="username">Nom public</label><input id="username" name="username" minLength={3} maxLength={30} required autoComplete="username" placeholder="Ex. Marie" /><label htmlFor="email">Email</label><input id="email" name="email" type="email" required autoComplete="email" /><label htmlFor="password">Mot de passe</label><input id="password" name="password" type="password" minLength={10} required autoComplete="new-password" /><div className="formactions"><span className="meta">Déjà membre ? <Link href="/login">Connectez-vous</Link></span><button className="button" type="submit" disabled={loading}>{loading ? "Création…" : "Créer le compte"}</button></div>{error && <p className="error" role="alert">{error}</p>}</form></main><SiteFooter /></>;
}
