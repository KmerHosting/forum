import { Breadcrumb, BreadcrumbItem, Column, Grid, Tile } from '@carbon/react';

const rules = [
  ['Respectez les personnes.', 'Aucun harcèlement, propos discriminatoire, menace ou attaque personnelle.'],
  ['Restez dans le sujet.', 'Choisissez la bonne catégorie et donnez un titre descriptif.'],
  ['Protégez vos données.', 'Ne publiez jamais mot de passe, clé API, adresse privée ou information client.'],
  ['Pas de spam ni de publicité abusive.', 'Les liens doivent aider à résoudre la question.'],
  ['Partagez des informations vérifiables.', 'Décrivez l’environnement, les erreurs et les étapes déjà tentées.'],
  ['Respectez les licences.', 'Citez vos sources et ne copiez pas de contenu protégé.'],
] as const;

export default function RulesPage() {
  return <main id="main-content" className="forum-page"><Grid><Column sm={4} md={8} lg={16}><Breadcrumb noTrailingSlash><BreadcrumbItem href="/">Forum</BreadcrumbItem><BreadcrumbItem isCurrentPage>Règles</BreadcrumbItem></Breadcrumb></Column><Column sm={4} md={7} lg={10}><div className="forum-page-heading"><p className="section-label">Charte de la communauté</p><h1>Règles du forum</h1><p>Ces règles gardent les échanges utiles, sûrs et respectueux pour tous.</p></div><div className="rules-list">{rules.map(([title, copy], index) => <Tile className="rule-tile" key={title}><span className="rule-tile__index">{String(index + 1).padStart(2, '0')}</span><div><h2>{title}</h2><p>{copy}</p></div></Tile>)}</div><Tile className="moderation-note"><p className="section-label">Modération</p><h2>Comment les signalements sont traités</h2><p>Les membres peuvent signaler un contenu. Les modérateurs peuvent masquer, fermer, archiver ou supprimer une discussion et suspendre un compte en cas d’abus.</p><p>Une décision de modération peut être réexaminée via <a href="mailto:support@kmerhosting.com">support@kmerhosting.com</a>.</p></Tile></Column></Grid></main>;
}
