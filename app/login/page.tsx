"use client";

import Link from "next/link";
import { FormEvent, useState } from "react";
import { useRouter } from "next/navigation";
import SiteFooter from "../components/SiteFooter";

export default function LoginPage() {
  const router = useRouter(); const [error, setError] = useState(""); const [loading, setLoading] = useState(false);
  async function submit(event: FormEvent<HTMLFormElement>) { event.preventDefault(); setLoading(true); setError(""); const data = Object.fromEntries(new FormData(event.currentTarget)); const response = await fetch("/api/auth/login", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(data) }); const result = await response.json(); if (!response.ok) { setError(result.error ?? "Connexion impossible."); setLoading(false); return; } router.push("/"); router.refresh(); }
  return <><a className="skip-link" href="#main-content">Aller au contenu</a><header className="topbar"><div className="shell"><Link className="brand" href="/">Kmer<span>Hosting</span> Communauté</Link><Link className="toplink" href="/register">Créer un compte</Link></div></header><main id="main-content" className="shell content"><form className="card formwrap auth-form" onSubmit={submit}><Link className="back" href="/">← Retour au forum</Link><p className="eyebrow">ACCÈS MEMBRE</p><h1>Se connecter</h1><label htmlFor="email">Email</label><input id="email" name="email" type="email" required autoComplete="email" /><label htmlFor="password">Mot de passe</label><input id="password" name="password" type="password" required autoComplete="current-password" /><div className="formactions"><span className="meta">Pas encore de compte ? <Link href="/register">Inscrivez-vous</Link></span><button className="button" type="submit" disabled={loading}>{loading ? "Connexion…" : "Se connecter"}</button></div>{error && <p className="error" role="alert">{error}</p>}</form></main><SiteFooter /></>;
}
