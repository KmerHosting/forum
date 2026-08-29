'use client';

import {
  Breadcrumb,
  BreadcrumbItem,
  Button,
  Column,
  ComposedModal,
  Form,
  Grid,
  InlineLoading,
  InlineNotification,
  ModalBody,
  ModalFooter,
  ModalHeader,
  Tag,
  TextArea,
  Tile,
} from '@carbon/react';
import { WarningAlt } from '@carbon/react/icons';
import { FormEvent, useCallback, useEffect, useState } from 'react';
import { useParams, useRouter } from 'next/navigation';

type Post = { id: number; body: string; author_name: string; created_at: string };
type Topic = { id: number; title: string; body: string; author_name: string; category_name: string; created_at: string; views: number; is_locked: number; status: string };
type User = { username: string };
type ReportTarget = { topicId?: number; replyId?: number } | null;

function formatDate(value: string) {
  const normalized = value.includes('T') ? value : value.replace(' ', 'T');
  const date = new Date(normalized.endsWith('Z') ? normalized : `${normalized}Z`);
  return Number.isNaN(date.getTime()) ? value : new Intl.DateTimeFormat('fr-FR', { dateStyle: 'medium', timeStyle: 'short' }).format(date);
}

export default function TopicPage() {
  const params = useParams<{ id: string }>();
  const router = useRouter();
  const [topic, setTopic] = useState<Topic>();
  const [replies, setReplies] = useState<Post[]>([]);
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [user, setUser] = useState<User | null>(null);
  const [reportTarget, setReportTarget] = useState<ReportTarget>(null);
  const [reportReason, setReportReason] = useState('');
  const [reporting, setReporting] = useState(false);
  const [reportNotice, setReportNotice] = useState('');

  const loadTopic = useCallback(async () => {
    setLoading(true);
    setError('');
    try {
      const response = await fetch(`/api/topics/${params.id}`, { cache: 'no-store' });
      const data = await response.json();
      if (!response.ok) throw new Error(data.error ?? 'Discussion introuvable.');
      setTopic(data.topic);
      setReplies(data.replies ?? []);
    } catch (reason: unknown) {
      setError(reason instanceof Error ? reason.message : 'Impossible de charger la discussion.');
    } finally {
      setLoading(false);
    }
  }, [params.id]);

  useEffect(() => { void loadTopic(); }, [loadTopic]);
  useEffect(() => {
    fetch('/api/auth/me', { cache: 'no-store' })
      .then((response) => response.json())
      .then((data) => setUser(data.user ?? null))
      .catch(() => undefined);
  }, []);

  async function reply(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError('');
    setSubmitting(true);
    const form = event.currentTarget;
    const data = Object.fromEntries(new FormData(form));
    try {
      const response = await fetch(`/api/topics/${params.id}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(data) });
      const result = await response.json();
      if (!response.ok) throw new Error(result.error ?? 'Impossible de répondre.');
      form.reset();
      await loadTopic();
      router.refresh();
    } catch (reason: unknown) {
      setError(reason instanceof Error ? reason.message : 'Impossible de répondre.');
    } finally {
      setSubmitting(false);
    }
  }

  async function submitReport() {
    if (!reportTarget || !reportReason.trim()) return;
    setReporting(true);
    setReportNotice('');
    try {
      const response = await fetch('/api/reports', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ ...reportTarget, reason: reportReason.trim() }) });
      const result = await response.json();
      if (!response.ok) throw new Error(result.error ?? 'Signalement impossible.');
      setReportTarget(null);
      setReportReason('');
      setReportNotice('Merci. Le signalement a été transmis à l’équipe de modération.');
    } catch (reason: unknown) {
      setReportNotice(reason instanceof Error ? reason.message : 'Signalement impossible.');
    } finally {
      setReporting(false);
    }
  }

  if (loading) {
    return <main id="main-content" className="forum-page"><Grid><Column sm={4} md={8} lg={12}><Tile className="forum-loading-tile" aria-live="polite" aria-busy="true">Chargement de la discussion…</Tile></Column></Grid></main>;
  }

  if (error && !topic) {
    return <main id="main-content" className="forum-page"><Grid><Column sm={4} md={8} lg={12}><InlineNotification kind="error" lowContrast hideCloseButton title="Impossible de charger cette discussion" subtitle={error} /><div className="forum-page-actions"><Button onClick={() => void loadTopic()}>Réessayer</Button></div></Column></Grid></main>;
  }

  if (!topic) return null;
  const closed = Boolean(topic.is_locked) || topic.status !== 'open';

  return (
    <main id="main-content" className="forum-page">
      <Grid>
        <Column sm={4} md={8} lg={16}>
          <Breadcrumb noTrailingSlash>
            <BreadcrumbItem href="/">Forum</BreadcrumbItem>
            <BreadcrumbItem isCurrentPage>{topic.title}</BreadcrumbItem>
          </Breadcrumb>
        </Column>
        <Column sm={4} md={8} lg={11}>
          <header className="topic-header">
            <div className="topic-header__tags">
              <Tag type="blue">{topic.category_name}</Tag>
              {closed ? <Tag type="cool-gray">Fermée</Tag> : null}
            </div>
            <h1>{topic.title}</h1>
            <div className="topic-header__meta">
              <span>Lancée par {topic.author_name}</span>
              <time dateTime={topic.created_at}>{formatDate(topic.created_at)}</time>
              <span>{topic.views} vues</span>
            </div>
          </header>

          {reportNotice ? <InlineNotification className="forum-inline-notice" kind={reportNotice.startsWith('Merci') ? 'success' : 'error'} lowContrast title={reportNotice} onCloseButtonClick={() => setReportNotice('')} /> : null}

          <Tile className="forum-post forum-post--origin">
            <div className="forum-post__head"><strong>{topic.author_name}</strong><time dateTime={topic.created_at}>{formatDate(topic.created_at)}</time></div>
            <div className="forum-post__body">{topic.body}</div>
            {user ? <Button kind="ghost" size="sm" renderIcon={WarningAlt} onClick={() => setReportTarget({ topicId: topic.id })}>Signaler</Button> : null}
          </Tile>

          {replies.length ? <section className="forum-replies" aria-labelledby="replies-heading"><h2 id="replies-heading">{replies.length} réponse{replies.length === 1 ? '' : 's'}</h2>{replies.map((post) => <Tile className="forum-post" key={post.id}><div className="forum-post__head"><strong>{post.author_name}</strong><time dateTime={post.created_at}>{formatDate(post.created_at)}</time></div><div className="forum-post__body">{post.body}</div>{user ? <Button kind="ghost" size="sm" renderIcon={WarningAlt} onClick={() => setReportTarget({ replyId: post.id })}>Signaler</Button> : null}</Tile>)}</section> : null}

          {user ? (
            <Tile className="forum-reply-composer">
              <Form onSubmit={reply}>
                <h2>Répondre</h2>
                <p>Connecté en tant que <strong>{user.username}</strong>.</p>
                <TextArea id="body" name="body" labelText="Message" maxLength={10000} required placeholder="Partagez une réponse utile…" disabled={closed} rows={8} />
                {closed ? <InlineNotification kind="info" lowContrast hideCloseButton title="Cette discussion est fermée" subtitle="Aucune nouvelle réponse ne peut être publiée." /> : null}
                {error ? <InlineNotification kind="error" lowContrast title="Impossible de publier la réponse" subtitle={error} onCloseButtonClick={() => setError('')} /> : null}
                <div className="forum-form-actions"><Button type="submit" disabled={submitting || closed}>{submitting ? 'Envoi…' : 'Répondre'}</Button>{submitting ? <InlineLoading description="Publication…" /> : null}</div>
              </Form>
            </Tile>
          ) : (
            <InlineNotification kind="info" lowContrast hideCloseButton title="Connectez-vous pour répondre" subtitle="La lecture est publique, la participation est réservée aux membres." />
          )}
        </Column>

        <Column sm={4} md={8} lg={5} className="topic-aside">
          <Tile>
            <p className="section-label">Discussion</p>
            <dl className="topic-stats"><div><dt>Réponses</dt><dd>{replies.length}</dd></div><div><dt>Vues</dt><dd>{topic.views}</dd></div><div><dt>État</dt><dd>{closed ? 'Fermée' : 'Ouverte'}</dd></div></dl>
          </Tile>
          {!user ? <Tile><h2>Participer</h2><p>Connectez-vous ou créez un compte pour répondre et signaler du contenu.</p><div className="topic-aside__actions"><Button href="/login" size="sm">Se connecter</Button><Button href="/register" kind="tertiary" size="sm">Créer un compte</Button></div></Tile> : null}
        </Column>
      </Grid>

      <ComposedModal open={Boolean(reportTarget)} onClose={() => { setReportTarget(null); setReportReason(''); }} size="sm">
        <ModalHeader label="Modération" title="Signaler ce contenu" closeModal={() => { setReportTarget(null); setReportReason(''); }} />
        <ModalBody>
          <p className="modal-copy">Expliquez brièvement pourquoi ce contenu doit être examiné par l’équipe de modération.</p>
          <TextArea id="report-reason" labelText="Motif" value={reportReason} onChange={(event) => setReportReason(event.target.value)} maxLength={1000} rows={5} />
        </ModalBody>
        <ModalFooter>
          <Button kind="secondary" onClick={() => { setReportTarget(null); setReportReason(''); }}>Annuler</Button>
          <Button disabled={!reportReason.trim() || reporting} onClick={() => void submitReport()}>{reporting ? 'Envoi…' : 'Envoyer le signalement'}</Button>
        </ModalFooter>
      </ComposedModal>
    </main>
  );
}
