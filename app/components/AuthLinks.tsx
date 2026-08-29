'use client';

import { OverflowMenu, OverflowMenuItem } from '@carbon/react';
import { User } from '@carbon/react/icons';
import { useRouter } from 'next/navigation';
import { useEffect, useState } from 'react';

type UserAccount = { username: string; role: string };

export default function AuthLinks() {
  const router = useRouter();
  const [user, setUser] = useState<UserAccount | null>(null);

  useEffect(() => {
    let active = true;
    fetch('/api/auth/me', { cache: 'no-store' })
      .then((response) => response.json())
      .then((data) => { if (active) setUser(data.user ?? null); })
      .catch(() => undefined);
    return () => { active = false; };
  }, []);

  const logout = async () => {
    await fetch('/api/auth/logout', { method: 'POST' });
    setUser(null);
    router.push('/');
    router.refresh();
  };

  return (
    <OverflowMenu
      align="bottom-end"
      aria-label={user ? `Compte de ${user.username}` : 'Compte du forum'}
      className="forum-header__account-menu cds--header__action"
      direction="bottom"
      flipped
      iconDescription={user ? `Compte de ${user.username}` : 'Compte du forum'}
      menuOptionsClass="forum-header__account-options"
      renderIcon={User}
      size="lg"
    >
      {user ? (
        <>
          <OverflowMenuItem itemText={user.username} disabled />
          {user.role !== 'member' ? <OverflowMenuItem href="/moderation" itemText="Modération" /> : null}
          <OverflowMenuItem itemText="Déconnexion" onClick={() => void logout()} hasDivider />
        </>
      ) : (
        <>
          <OverflowMenuItem href="/login" itemText="Se connecter" />
          <OverflowMenuItem href="/register" itemText="Créer un compte" />
        </>
      )}
    </OverflowMenu>
  );
}
