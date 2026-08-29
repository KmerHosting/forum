'use client';

import {
  Button,
  ClickableTile,
  Column,
  Grid,
  InlineNotification,
  Link as CarbonLink,
  Search,
  SkeletonText,
  Tag,
  Tile,
} from '@carbon/react';
import { Add } from '@carbon/react/icons';
import { Suspense, useEffect, useMemo, useState } from 'react';
import { useSearchParams } from 'next/navigation';

type Category = { id: number; slug: string; name: string; description: string };
type Topic = { id: number; title: string; author_name: string; category_name: string; reply_count: number; last_activity_at: string; is_pinned: number; is_locked: number; status: string };

function formatDate(value: string) {
  const normalized = value.includes('T') ? value : value.replace(' ', 'T');
  const date = new Date(normalized.endsWith('Z') ? normalized : `${normalized}Z`);
  return Number.isNaN(date.getTime()) ? value : new Intl.DateTimeFormat('fr-FR', { day: 'numeric', month: 'short', year: 'numeric' }).format(date);
}

function TopicSkeleton() {
  return <div className="forum-topic-skeleton" aria-live="polite" aria-busy="true">{[0, 1, 2].map((item) => <Tile key={item}><SkeletonText width="28%" /><SkeletonText heading width="72%" /><SkeletonText width="46%" /></Tile>)}</div>;
}

function HomeContent() {
  const searchParams = useSearchParams();
  const selectedCategory = searchParams.get('category') ?? '';
  const search = searchParams.get('q') ?? '';
  const [categories, setCategories] = useState<Category[]>([]);
  const [topics, setTopics] = useState<Topic[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState('');

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError('');
    const query = new URLSearchParams();
    if (selectedCategory) query.set('category', selectedCategory);
    if (search) query.set('q', search);
    const topicUrl = query.toString() ? `/api/topics?${query}` : '/api/topics';

    Promise.all([fetch('/api/categories'), fetch(topicUrl)])
      .then(async ([categoriesResponse, topicsResponse]) => {
        if (!categoriesResponse.ok || !topicsResponse.ok) throw new Error('Impossible de charger le forum.');
        const [categoriesPayload, topicsPayload] = await Promise.all([categoriesResponse.json(), topicsResponse.json()]);
        if (!cancelled) {
          setCategories(categoriesPayload.categories ?? []);
          setTopics(topicsPayload.topics ?? []);
        }
      })
      .catch((reason: unknown) => { if (!cancelled) setError(reason instanceof Error ? reason.message : 'Impossible de charger le forum.'); })
      .finally(() => { if (!cancelled) setLoading(false); });

    return () => { cancelled = true; };
  }, [selectedCategory, search]);

  const selectedName = useMemo(() => categories.find((category) => category.slug === selectedCategory)?.name, [categories, selectedCategory]);

  return (
    <>
      <section className="forum-hero" aria-labelledby="forum-title">
        <Grid>
          <Column sm={4} md={6} lg={10}>
            <p className="section-label">Communauté KmerHosting</p>
            <h1 id="forum-title">Le forum KmerHosting</h1>
            <p>Posez une question, partagez une solution et échangez avec les membres sur l’hébergement, les domaines, l’email et l’infrastructure.</p>
          </Column>
        </Grid>
      </section>

      <main id="main-content" className="forum-main">
        <Grid>
          <Column sm={4} md={8} lg={4}>
            <aside className="forum-categories" aria-labelledby="categories-title">
              <p className="section-label">Navigation</p>
              <h2 id="categories-title">Catégories</h2>
              <nav aria-label="Catégories du forum">
                <CarbonLink className={!selectedCategory ? 'forum-category-link forum-category-link--active' : 'forum-category-link'} href="/" aria-current={!selectedCategory ? 'page' : undefined}>
                  <strong>Toutes les discussions</strong>
                  <span>Activité de toutes les catégories</span>
                </CarbonLink>
                {categories.map((category) => (
                  <CarbonLink
                    className={selectedCategory === category.slug ? 'forum-category-link forum-category-link--active' : 'forum-category-link'}
                    href={`/?category=${encodeURIComponent(category.slug)}`}
                    aria-current={selectedCategory === category.slug ? 'page' : undefined}
                    key={category.id}
                  >
                    <strong>{category.name}</strong>
                    <span>{category.description}</span>
                  </CarbonLink>
                ))}
              </nav>
            </aside>
          </Column>

          <Column sm={4} md={8} lg={12}>
            <section className="forum-discussions" aria-labelledby="topics-heading">
              <div className="forum-section-heading">
                <div>
                  <p className="section-label">{selectedName ? `Catégorie · ${selectedName}` : 'Activité récente'}</p>
                  <h2 id="topics-heading">{selectedName || 'Discussions récentes'}</h2>
                </div>
                <Button href="/topics/new" size="md" renderIcon={Add}>Nouvelle discussion</Button>
              </div>

              <form className="forum-search" role="search" action="/">
                {selectedCategory ? <input type="hidden" name="category" value={selectedCategory} /> : null}
                <Search
                  id="forum-search-input"
                  name="q"
                  labelText="Rechercher dans le forum"
                  defaultValue={search}
                  placeholder="DNS, VPS, email…"
                  size="lg"
                />
              </form>

              {loading ? <TopicSkeleton /> : error ? (
                <InlineNotification
                  kind="error"
                  lowContrast
                  hideCloseButton
                  title="Le forum est temporairement indisponible"
                  subtitle={error}
                  actions={<Button kind="ghost" size="sm" onClick={() => window.location.reload()}>Réessayer</Button>}
                />
              ) : topics.length ? (
                <div className="forum-topic-list" role="list">
                  {topics.map((topic) => (
                    <ClickableTile className="forum-topic" href={`/topics/${topic.id}`} key={topic.id}>
                      <div className="forum-topic__copy">
                        <div className="forum-topic__tags">
                          <Tag type="blue" size="sm">{topic.category_name}</Tag>
                          {topic.is_pinned ? <Tag type="purple" size="sm">Épinglée</Tag> : null}
                          {topic.is_locked ? <Tag type="cool-gray" size="sm">Fermée</Tag> : null}
                        </div>
                        <h3>{topic.title}</h3>
                        <span>Par {topic.author_name}</span>
                      </div>
                      <div className="forum-topic__meta">
                        <strong>{topic.reply_count}</strong>
                        <span>réponse{topic.reply_count === 1 ? '' : 's'}</span>
                        <time dateTime={topic.last_activity_at}>{formatDate(topic.last_activity_at)}</time>
                      </div>
                    </ClickableTile>
                  ))}
                </div>
              ) : (
                <Tile className="forum-empty-state">
                  <h3>Aucune discussion dans cette catégorie.</h3>
                  <p>Soyez le premier à lancer une conversation utile.</p>
                  <Button href="/topics/new" renderIcon={Add}>Créer une discussion</Button>
                </Tile>
              )}
            </section>
          </Column>
        </Grid>
      </main>
    </>
  );
}

export default function Home() {
  return <Suspense fallback={<main id="main-content" className="forum-main"><Grid><Column sm={4} md={8} lg={12}><TopicSkeleton /></Column></Grid></main>}><HomeContent /></Suspense>;
}
