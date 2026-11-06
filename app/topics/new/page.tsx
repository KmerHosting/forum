'use client';

import { FloatingToast } from '../../../components/floating-toast';
import {
  Breadcrumb,
  BreadcrumbItem,
  Button,
  Column,
  Form,
  Grid,
  InlineLoading,
  InlineNotification,
  Select,
  SelectItem,
  TextArea,
  TextInput,
  Tile,
} from '@carbon/react';
import { Add } from '@carbon/react/icons';
import { FormEvent, useEffect, useState } from 'react';
import { useRouter } from 'next/navigation';

type Category = { id: number; name: string };
type User = { username: string };

export default function NewTopic() {
  const router = useRouter();
  const [categories, setCategories] = useState<Category[]>([]);
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [user, setUser] = useState<User | null>(null);
  const [authLoading, setAuthLoading] = useState(true);

  useEffect(() => {
    Promise.all([fetch('/api/categories', { cache: 'no-store' }), fetch('/api/auth/me', { cache: 'no-store' })])
      .then(async ([categoriesResponse, authResponse]) => {
        if (!categoriesResponse.ok) throw new Error('Impossible de charger les catégories.');
        const [data, auth] = await Promise.all([categoriesResponse.json(), authResponse.json()]);
        setCategories(data.categories ?? []);
        setUser(auth.user ?? null);
      })
      .catch((reason: unknown) => setError(reason instanceof Error ? reason.message : 'Impossible de charger les catégories.'))
      .finally(() => { setLoading(false); setAuthLoading(false); });
  }, []);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError('');
    setSubmitting(true);
    const data = Object.fromEntries(new FormData(event.currentTarget));
    try {
      const response = await fetch('/api/topics', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ categoryId: Number(data.categoryId), title: data.title, body: data.body, authorName: data.authorName }) });
      const result = await response.json();
      if (!response.ok) throw new Error(result.error ?? 'Impossible de publier.');
      router.push(`/topics/${result.id}`);
    } catch (reason: unknown) {
      setError(reason instanceof Error ? reason.message : 'Impossible de publier.');
      setSubmitting(false);
    }
  }

  return (
    <main id="main-content" className="forum-page">
      <Grid>
        <Column sm={4} md={8} lg={16}>
          <Breadcrumb noTrailingSlash>
            <BreadcrumbItem href="/">Forum</BreadcrumbItem>
            <BreadcrumbItem isCurrentPage>Nouvelle discussion</BreadcrumbItem>
          </Breadcrumb>
        </Column>
        <Column sm={4} md={7} lg={10}>
          <div className="forum-page-heading">
            <p className="section-label">Partager avec la communauté</p>
            <h1>Nouvelle discussion</h1>
            <p>Donnez un titre précis, choisissez la bonne catégorie et ajoutez le contexte nécessaire pour obtenir une réponse utile.</p>
          </div>

          {!authLoading && !user ? (
            <Tile className="forum-empty-state">
              <h2>Connectez-vous pour participer</h2>
              <p>La lecture est publique, mais la création de discussions est réservée aux membres.</p>
              <div className="forum-page-actions"><Button href="/login">Se connecter</Button><Button href="/register" kind="tertiary">Créer un compte</Button></div>
            </Tile>
          ) : (
            <Tile className="forum-form-surface">
              <Form onSubmit={submit}>
                <p className="forum-form-context">Connecté en tant que <strong>{user?.username || '…'}</strong>.</p>
                <Select id="categoryId" name="categoryId" labelText="Catégorie" required defaultValue="" disabled={loading || !categories.length}>
                  <SelectItem value="" text={loading ? 'Chargement…' : 'Choisir une catégorie'} disabled hidden />
                  {categories.map((category) => <SelectItem value={String(category.id)} text={category.name} key={category.id} />)}
                </Select>
                <TextInput id="title" name="title" labelText="Titre" minLength={3} maxLength={160} required placeholder="Décrivez le sujet en une phrase" />
                <TextArea id="body" name="body" labelText="Message" maxLength={10000} required placeholder="Décrivez votre question, votre environnement et ce que vous avez déjà essayé…" rows={10} />
                <FloatingToast kind="error" title={error ? 'Impossible de publier' : null} subtitle={error || undefined} onClose={() => setError('')} />
                <div className="forum-form-actions">
                  <Button type="submit" disabled={submitting || loading || !categories.length} renderIcon={Add}>{submitting ? 'Publication…' : 'Publier la discussion'}</Button>
                  {submitting ? <InlineLoading description="Publication…" /> : null}
                </div>
              </Form>
            </Tile>
          )}
        </Column>
      </Grid>
    </main>
  );
}
