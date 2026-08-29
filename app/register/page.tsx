'use client';

import { Breadcrumb, BreadcrumbItem, Button, Column, Form, Grid, InlineLoading, InlineNotification, PasswordInput, TextInput, Tile } from '@carbon/react';
import { UserFollow } from '@carbon/react/icons';
import { FormEvent, useState } from 'react';
import { useRouter } from 'next/navigation';

export default function RegisterPage() {
  const router = useRouter();
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setLoading(true);
    setError('');
    const data = Object.fromEntries(new FormData(event.currentTarget));
    try {
      const response = await fetch('/api/auth/register', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(data) });
      const result = await response.json();
      if (!response.ok) throw new Error(result.error ?? 'Inscription impossible.');
      router.push('/');
      router.refresh();
    } catch (reason: unknown) {
      setError(reason instanceof Error ? reason.message : 'Inscription impossible.');
      setLoading(false);
    }
  }

  return <main id="main-content" className="forum-page"><Grid><Column sm={4} md={8} lg={16}><Breadcrumb noTrailingSlash><BreadcrumbItem href="/">Forum</BreadcrumbItem><BreadcrumbItem isCurrentPage>Créer un compte</BreadcrumbItem></Breadcrumb></Column><Column sm={4} md={6} lg={8} className="auth-column"><div className="forum-page-heading"><p className="section-label">Rejoindre la communauté</p><h1>Créer un compte</h1><p>Un compte vous permet de publier, répondre et signaler du contenu à la modération.</p></div><Tile className="forum-form-surface"><Form onSubmit={submit}><TextInput id="username" name="username" labelText="Nom public" minLength={3} maxLength={30} required autoComplete="username" helperText="3 à 30 caractères." /><TextInput id="email" name="email" type="email" labelText="Email" required autoComplete="email" /><PasswordInput id="password" name="password" labelText="Mot de passe" minLength={10} required autoComplete="new-password" helperText="Au moins 10 caractères." />{error ? <InlineNotification kind="error" lowContrast title="Inscription impossible" subtitle={error} onCloseButtonClick={() => setError('')} /> : null}<div className="forum-form-actions"><Button type="submit" disabled={loading} renderIcon={UserFollow}>{loading ? 'Création…' : 'Créer le compte'}</Button>{loading ? <InlineLoading description="Création…" /> : null}</div></Form><div className="auth-alternative"><span>Déjà membre ?</span><Button href="/login" kind="ghost" size="sm">Se connecter</Button></div></Tile></Column></Grid></main>;
}
