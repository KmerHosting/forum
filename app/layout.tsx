import type { Metadata, Viewport } from 'next';
import '@carbon/styles/css/styles.css';
import './styles.css';
import SiteHeader from './components/SiteHeader';
import SiteFooter from './components/SiteFooter';

export const viewport: Viewport = {
  width: 'device-width',
  initialScale: 1,
  colorScheme: 'light dark',
  themeColor: '#161616',
};

export const metadata: Metadata = {
  metadataBase: new URL('https://forum.kmerhosting.com'),
  title: { default: 'KmerHosting Forum', template: '%s | KmerHosting Forum' },
  description: 'Forum communautaire KmerHosting pour les questions d’hébergement, de domaines, d’email et d’infrastructure.',
  alternates: { canonical: 'https://forum.kmerhosting.com' },
  icons: {
    icon: [
      { url: '/favicon_io/favicon.ico' },
      { url: '/favicon_io/favicon-16x16.png', sizes: '16x16', type: 'image/png' },
      { url: '/favicon_io/favicon-32x32.png', sizes: '32x32', type: 'image/png' },
    ],
    apple: [{ url: '/favicon_io/apple-touch-icon.png', sizes: '180x180', type: 'image/png' }],
    other: [{ rel: 'manifest', url: '/favicon_io/site.webmanifest' }],
  },
};

export default function RootLayout({ children }: Readonly<{ children: React.ReactNode }>) {
  return (
    <html lang="fr">
      <body>
        <SiteHeader />
        <div className="forum-shell">{children}</div>
        <SiteFooter />
      </body>
    </html>
  );
}
