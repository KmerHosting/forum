import { readFile } from 'node:fs/promises';

const pkg = JSON.parse(await readFile('package.json', 'utf8'));
const files = {
  layout: await readFile('app/layout.tsx', 'utf8'),
  home: await readFile('app/page.tsx', 'utf8'),
  header: await readFile('app/components/SiteHeader.tsx', 'utf8'),
  footer: await readFile('app/components/SiteFooter.tsx', 'utf8'),
  topic: await readFile('app/topics/[id]/page.tsx', 'utf8'),
  newTopic: await readFile('app/topics/new/page.tsx', 'utf8'),
  styles: await readFile('app/styles.css', 'utf8'),
};
const violations = [];

for (const dependency of ['@carbon/react', '@carbon/icons-react', '@carbon/styles']) {
  if (!pkg.dependencies?.[dependency]) violations.push(`Missing Carbon dependency: ${dependency}`);
}
for (const dependency of ['tailwindcss', 'bootstrap', '@mui/material', 'antd', '@chakra-ui/react', 'lucide-react']) {
  if (pkg.dependencies?.[dependency] || pkg.devDependencies?.[dependency]) violations.push(`Parallel UI/icon dependency is not allowed: ${dependency}`);
}
for (const required of ['@carbon/styles/css/styles.css', 'SiteHeader', 'SiteFooter']) {
  if (!files.layout.includes(required)) violations.push(`Root forum layout is missing ${required}.`);
}
for (const required of ['HeaderContainer', 'HeaderMenuButton', 'HeaderName', 'HeaderNavigation', 'SideNav', 'SkipToContent']) {
  if (!files.header.includes(required)) violations.push(`Forum header is missing Carbon UI Shell primitive ${required}.`);
}
for (const required of ['Grid', 'Column', 'Search', 'ClickableTile', 'Tag', 'InlineNotification']) {
  if (!files.home.includes(required)) violations.push(`Forum homepage is missing Carbon primitive ${required}.`);
}
for (const required of ['Breadcrumb', 'ComposedModal', 'TextArea', 'InlineNotification', 'Tag', 'Tile']) {
  if (!files.topic.includes(required)) violations.push(`Topic experience is missing Carbon primitive ${required}.`);
}
for (const required of ['Form', 'Select', 'TextInput', 'TextArea', 'Button']) {
  if (!files.newTopic.includes(required)) violations.push(`New-topic flow is missing Carbon primitive ${required}.`);
}
// Footer = the kmerhosting.com footer: prices in USD (no fixed XAF rate), Partners and the
// /affiliates page instead of a direct Dashboard link, no Roadmap.
for (const required of ['Theme', 'Accordion', 'TextInput', 'Button', 'System status', 'Partners', "site('/affiliates')", 'Trademark guidelines']) {
  if (!files.footer.includes(required)) violations.push(`Canonical footer is missing ${required}.`);
}
for (const outdated of ['570 XAF', '?view=affiliate', '/roadmap']) {
  if (files.footer.includes(outdated)) violations.push(`Canonical footer must not contain outdated link or text ${outdated}.`);
}
for (const token of ['var(--cds-background)', 'var(--cds-text-primary)', 'var(--cds-layer-01)', 'var(--cds-border-subtle-01)', 'prefers-reduced-motion']) {
  if (!files.styles.includes(token)) violations.push(`Forum styles are missing Carbon token or accessibility rule ${token}.`);
}
const combined = Object.values(files).join('\n');
for (const legacy of ['--brand:', '--portal-', '←', '→', 'ArrowRight', 'window.prompt(', 'window.alert(']) {
  if (combined.includes(legacy)) violations.push(`Legacy or non-Carbon public UX artifact must not return: ${legacy}.`);
}

if (violations.length) {
  console.error(`Carbon forum audit failed:\n${violations.map((item) => `- ${item}`).join('\n')}`);
  process.exit(1);
}

console.log('Carbon forum audit passed.');
