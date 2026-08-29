'use client';

import { Breadcrumb, BreadcrumbItem, Button, Column, Form, Grid, InlineLoading, InlineNotification, PasswordInput, TextInput, Tile } from '@carbon/react';
import { Login } from '@carbon/react/icons';
import { FormEvent, useState } from 'react';
import { useRouter } from 'next/navigation';

export default function LoginPage() {
  const router = useRouter();
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setLoading(true);
    setError('');
    const data = Object.fromEntries(new FormData(event.currentTarget));
    try {
      const response = await fetch('/api/auth/login', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(data) });
      const result = await response.json();
      if (!response.ok) throw new Error(result.error ?? 'Connexion impossible.');
      router.push('/');
      router.refresh();
    } catch (reason: unknown) {
      setError(reason instanceof Error ? reason.message : 'Connexion impossible.');
      setLoading(false);
    }
  }

  return <main id="main-content" className="forum-page"><Grid><Column sm={4} md={8} lg={16}><Breadcrumb noTrailingSlash><BreadcrumbItem href="/">Forum</BreadcrumbItem><BreadcrumbItem isCurrentPage>Connexion</BreadcrumbItem></Breadcrumb></Column><Column sm={4} md={6} lg={8} className="auth-column"><div className="forum-page-heading"><p className="section-label">Accès membre</p><h1>Se connecter</h1><p>Retrouvez vos discussions et participez à la communauté KmerHosting.</p></div><Tile className="forum-form-surface"><Form onSubmit={submit}><TextInput id="email" name="email" type="email" labelText="Email" required autoComplete="email" /><PasswordInput id="password" name="password" labelText="Mot de passe" required autoComplete="current-password" />{error ? <InlineNotification kind="error" lowContrast title="Connexion impossible" subtitle={error} onCloseButtonClick={() => setError('')} /> : null}<div className="forum-form-actions"><Button type="submit" disabled={loading} renderIcon={Login}>{loading ? 'Connexion…' : 'Se connecter'}</Button>{loading ? <InlineLoading description="Connexion…" /> : null}</div></Form><div className="auth-alternative"><span>Pas encore de compte ?</span><Button href="/register" kind="ghost" size="sm">Créer un compte</Button></div></Tile></Column></Grid></main>;
}
