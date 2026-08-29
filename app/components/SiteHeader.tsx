'use client';

import {
  Header,
  HeaderContainer,
  HeaderGlobalBar,
  HeaderMenuButton,
  HeaderMenuItem,
  HeaderName,
  HeaderNavigation,
  SideNav,
  SideNavItems,
  SideNavLink,
  SkipToContent,
} from '@carbon/react';
import { usePathname } from 'next/navigation';
import AuthLinks from './AuthLinks';

const navigation = [
  { label: 'Forum', href: '/' },
  { label: 'Règles', href: '/rules' },
] as const;

function isActive(pathname: string, href: string) {
  if (href === '/') return pathname === '/' || pathname.startsWith('/topics');
  return pathname === href || pathname.startsWith(`${href}/`);
}

export default function SiteHeader() {
  const pathname = usePathname();

  return (
    <HeaderContainer
      render={({ isSideNavExpanded, onClickSideNavExpand }) => (
        <>
          <Header aria-label="KmerHosting Forum">
            <SkipToContent href="#main-content" />
            <HeaderMenuButton
              aria-label={isSideNavExpanded ? 'Fermer la navigation' : 'Ouvrir la navigation'}
              aria-expanded={isSideNavExpanded}
              isActive={isSideNavExpanded}
              onClick={onClickSideNavExpand}
            />
            <HeaderName href="/" prefix="KmerHosting">Forum</HeaderName>
            <HeaderNavigation aria-label="Navigation principale du forum">
              {navigation.map((item) => (
                <HeaderMenuItem key={item.href} href={item.href} isActive={isActive(pathname, item.href)}>
                  {item.label}
                </HeaderMenuItem>
              ))}
            </HeaderNavigation>
            <HeaderGlobalBar>
              <AuthLinks />
            </HeaderGlobalBar>
          </Header>
          <SideNav
            aria-label="Navigation mobile du forum"
            expanded={isSideNavExpanded}
            isChildOfHeader
            isPersistent={false}
            onOverlayClick={onClickSideNavExpand}
          >
            <SideNavItems>
              {navigation.map((item) => (
                <SideNavLink
                  key={item.href}
                  href={item.href}
                  isActive={isActive(pathname, item.href)}
                  onClick={onClickSideNavExpand}
                >
                  {item.label}
                </SideNavLink>
              ))}
            </SideNavItems>
          </SideNav>
        </>
      )}
    />
  );
}
