'use client';

import { Button, InlineNotification } from '@carbon/react';
import { useEffect } from 'react';

export default function ErrorPage({ error, reset }: { error: Error & { digest?: string }; reset: () => void }) {
  useEffect(() => { console.error(error); }, [error]);
  return <main id="main-content" className="forum-system-state"><p className="section-label">Erreur</p><h1>Le forum ne peut pas être affiché.</h1><InlineNotification kind="error" lowContrast hideCloseButton title="Une erreur est survenue" subtitle="Réessayez dans un instant." /><div className="forum-page-actions"><Button type="button" onClick={reset}>Réessayer</Button><Button href="/" kind="tertiary">Accueil du forum</Button></div></main>;
}
