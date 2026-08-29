'use client';

import {
  Breadcrumb,
  BreadcrumbItem,
  Button,
  Column,
  ComposedModal,
  DataTableSkeleton,
  Grid,
  InlineNotification,
  ModalBody,
  ModalFooter,
  ModalHeader,
  Tab,
  TabList,
  TabPanel,
  TabPanels,
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TableHeader,
  TableRow,
  Tabs,
  Tag,
} from '@carbon/react';
import { TrashCan } from '@carbon/react/icons';
import { useCallback, useEffect, useState } from 'react';

type Topic = { id: number; title: string; category_name: string; reply_count: number; is_pinned: number; is_locked: number; status: string };
type User = { id: number; username: string; email: string; role: string; status: string };
type Report = { id: number; reason: string; status: string; reporter_name: string; topic_id?: number; reply_id?: number };

export default function ModerationPage() {
  const [allowed, setAllowed] = useState<boolean | null>(null);
  const [topics, setTopics] = useState<Topic[]>([]);
  const [users, setUsers] = useState<User[]>([]);
  const [reports, setReports] = useState<Report[]>([]);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<Topic | null>(null);

  const load = useCallback(async () => {
    setError('');
    try {
      const me = await fetch('/api/auth/me', { cache: 'no-store' }).then((response) => response.json());
      const ok = me.user?.role === 'admin' || me.user?.role === 'moderator';
      setAllowed(ok);
      if (!ok) return;
      const [topicResponse, userResponse, reportResponse] = await Promise.all([
        fetch('/api/admin/topics'),
        fetch('/api/admin/users'),
        fetch('/api/admin/reports'),
      ]);
      if (!topicResponse.ok || !userResponse.ok || !reportResponse.ok) throw new Error('Impossible de charger les données de modération.');
      const [topicData, userData, reportData] = await Promise.all([topicResponse.json(), userResponse.json(), reportResponse.json()]);
      setTopics(topicData.topics ?? []);
      setUsers(userData.users ?? []);
      setReports(reportData.reports ?? []);
    } catch (reason: unknown) {
      setError(reason instanceof Error ? reason.message : 'Impossible de charger la modération.');
    }
  }, []);

  useEffect(() => { void load(); }, [load]);

  async function run(action: () => Promise<Response>) {
    setBusy(true);
    setError('');
    try {
      const response = await action();
      if (!response.ok) throw new Error('La modification n’a pas pu être enregistrée.');
      await load();
    } catch (reason: unknown) {
      setError(reason instanceof Error ? reason.message : 'La modification n’a pas pu être enregistrée.');
    } finally {
      setBusy(false);
    }
  }

  const topicAction = (id: number, changes: Record<string, unknown>) => run(() => fetch(`/api/admin/topics/${id}`, { method: 'PATCH', headers: { 'content-type': 'application/json' }, body: JSON.stringify(changes) }));
  const userAction = (id: number, changes: Record<string, string>) => run(() => fetch(`/api/admin/users/${id}`, { method: 'PATCH', headers: { 'content-type': 'application/json' }, body: JSON.stringify(changes) }));
  const reportAction = (id: number, status: string) => run(() => fetch('/api/admin/reports', { method: 'PATCH', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ id, status }) }));
  const deleteTopic = async () => {
    if (!deleteTarget) return;
    await run(() => fetch(`/api/admin/topics/${deleteTarget.id}`, { method: 'DELETE' }));
    setDeleteTarget(null);
  };

  return (
    <main id="main-content" className="forum-page moderation-page">
      <Grid>
        <Column sm={4} md={8} lg={16}>
          <Breadcrumb noTrailingSlash><BreadcrumbItem href="/">Forum</BreadcrumbItem><BreadcrumbItem isCurrentPage>Modération</BreadcrumbItem></Breadcrumb>
        </Column>
        <Column sm={4} md={8} lg={16}>
          <div className="forum-page-heading"><p className="section-label">Espace équipe</p><h1>Modération</h1><p>Gérez les discussions, les signalements et les comptes avec des actions explicites et traçables.</p></div>
          {allowed === null ? <DataTableSkeleton columnCount={4} rowCount={5} showHeader showToolbar={false} /> : !allowed ? <InlineNotification kind="error" lowContrast hideCloseButton title="Accès réservé aux modérateurs" subtitle="Votre compte ne dispose pas des permissions nécessaires." /> : error ? <InlineNotification kind="error" lowContrast title="Impossible de charger la modération" subtitle={error} onCloseButtonClick={() => setError('')} /> : (
            <Tabs>
              <TabList aria-label="Sections de modération" contained>
                <Tab>Discussions ({topics.length})</Tab>
                <Tab>Signalements ({reports.filter((report) => report.status === 'open').length})</Tab>
                <Tab>Membres ({users.length})</Tab>
              </TabList>
              <TabPanels>
                <TabPanel>
                  <TableContainer title="Discussions" description="Épinglage, verrouillage, archivage et suppression.">
                    <Table aria-label="Discussions à modérer"><TableHead><TableRow><TableHeader>Discussion</TableHeader><TableHeader>État</TableHeader><TableHeader>Réponses</TableHeader><TableHeader>Actions</TableHeader></TableRow></TableHead><TableBody>{topics.map((topic) => <TableRow key={topic.id}><TableCell><a href={`/topics/${topic.id}`}><strong>{topic.title}</strong></a><span className="table-secondary">{topic.category_name}</span></TableCell><TableCell><div className="tag-row">{topic.is_pinned ? <Tag type="purple" size="sm">Épinglée</Tag> : null}{topic.is_locked ? <Tag type="cool-gray" size="sm">Fermée</Tag> : <Tag type="green" size="sm">Ouverte</Tag>}{topic.status === 'archived' ? <Tag type="warm-gray" size="sm">Archivée</Tag> : null}</div></TableCell><TableCell>{topic.reply_count}</TableCell><TableCell><div className="moderation-actions"><Button kind="ghost" size="sm" disabled={busy} onClick={() => void topicAction(topic.id, { isPinned: !topic.is_pinned })}>{topic.is_pinned ? 'Désépingler' : 'Épingler'}</Button><Button kind="ghost" size="sm" disabled={busy} onClick={() => void topicAction(topic.id, { isLocked: !topic.is_locked })}>{topic.is_locked ? 'Ouvrir' : 'Fermer'}</Button><Button kind="ghost" size="sm" disabled={busy} onClick={() => void topicAction(topic.id, { status: topic.status === 'archived' ? 'open' : 'archived' })}>{topic.status === 'archived' ? 'Restaurer' : 'Archiver'}</Button><Button kind="danger--ghost" size="sm" renderIcon={TrashCan} disabled={busy} onClick={() => setDeleteTarget(topic)}>Supprimer</Button></div></TableCell></TableRow>)}</TableBody></Table>
                  </TableContainer>
                </TabPanel>
                <TabPanel>
                  <TableContainer title="Signalements" description="Examinez chaque motif avant de le résoudre ou de le rejeter.">
                    <Table aria-label="Signalements"><TableHead><TableRow><TableHeader>Motif</TableHeader><TableHeader>Signalé par</TableHeader><TableHeader>État</TableHeader><TableHeader>Actions</TableHeader></TableRow></TableHead><TableBody>{reports.map((report) => <TableRow key={report.id}><TableCell>{report.reason}</TableCell><TableCell>{report.reporter_name || 'membre'}</TableCell><TableCell><Tag size="sm" type={report.status === 'open' ? 'red' : 'cool-gray'}>{report.status}</Tag></TableCell><TableCell>{report.status === 'open' ? <div className="moderation-actions"><Button kind="ghost" size="sm" disabled={busy} onClick={() => void reportAction(report.id, 'resolved')}>Résoudre</Button><Button kind="ghost" size="sm" disabled={busy} onClick={() => void reportAction(report.id, 'dismissed')}>Rejeter</Button></div> : '—'}</TableCell></TableRow>)}</TableBody></Table>
                  </TableContainer>
                </TabPanel>
                <TabPanel>
                  <TableContainer title="Membres" description="Gérez les rôles et l’état des comptes de la communauté.">
                    <Table aria-label="Membres"><TableHead><TableRow><TableHeader>Membre</TableHeader><TableHeader>Rôle</TableHeader><TableHeader>État</TableHeader><TableHeader>Actions</TableHeader></TableRow></TableHead><TableBody>{users.map((member) => <TableRow key={member.id}><TableCell><strong>{member.username}</strong><span className="table-secondary">{member.email}</span></TableCell><TableCell>{member.role}</TableCell><TableCell><Tag size="sm" type={member.status === 'active' ? 'green' : 'red'}>{member.status}</Tag></TableCell><TableCell>{member.role !== 'admin' ? <div className="moderation-actions"><Button kind="ghost" size="sm" disabled={busy} onClick={() => void userAction(member.id, { status: member.status === 'suspended' ? 'active' : 'suspended' })}>{member.status === 'suspended' ? 'Réactiver' : 'Suspendre'}</Button><Button kind="ghost" size="sm" disabled={busy} onClick={() => void userAction(member.id, { role: member.role === 'moderator' ? 'member' : 'moderator' })}>{member.role === 'moderator' ? 'Retirer modérateur' : 'Nommer modérateur'}</Button></div> : '—'}</TableCell></TableRow>)}</TableBody></Table>
                  </TableContainer>
                </TabPanel>
              </TabPanels>
            </Tabs>
          )}
        </Column>
      </Grid>

      <ComposedModal open={Boolean(deleteTarget)} onClose={() => setDeleteTarget(null)} size="sm">
        <ModalHeader label="Modération" title="Supprimer définitivement cette discussion ?" closeModal={() => setDeleteTarget(null)} />
        <ModalBody><p>Cette action supprime « {deleteTarget?.title} ». Elle ne peut pas être annulée.</p></ModalBody>
        <ModalFooter><Button kind="secondary" disabled={busy} onClick={() => setDeleteTarget(null)}>Annuler</Button><Button kind="danger" disabled={busy} onClick={() => void deleteTopic()}>Supprimer</Button></ModalFooter>
      </ComposedModal>
    </main>
  );
}
