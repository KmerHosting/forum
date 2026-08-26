"use client";

import Link from "next/link";
import { useEffect, useState } from "react";

type User = { username: string; role: string };

export default function AuthLinks() {
  const [user, setUser] = useState<User | null>(null);
  useEffect(() => { fetch("/api/auth/me", { cache: "no-store" }).then((response) => response.json()).then((data) => setUser(data.user ?? null)).catch(() => undefined); }, []);
  async function logout() { await fetch("/api/auth/logout", { method: "POST" }); window.location.href = "/"; }
  if (!user) return <span className="auth-links"><Link href="/login">Se connecter</Link><Link className="auth-cta" href="/register">Créer un compte</Link></span>;
  return <span className="auth-links"><span className="auth-user">{user.username}</span>{user.role !== "member" && <Link href="/moderation">Modération</Link>}<button type="button" onClick={logout}>Déconnexion</button></span>;
}
