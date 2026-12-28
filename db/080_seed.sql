-- What the forum starts with: settings, categories and badges. Rows that exist are left as they are,
-- so running it again never undoes what an administrator changed. The texts in every language are
-- in web/messages: category.<slug>.name, badge.<slug>.name and so on.
set lock_timeout = '2s';

insert into forum.settings (key, value)
select d.key, d.value from jsonb_each(forum.setting_defaults()) d
on conflict (key) do nothing;

insert into forum.categories (slug, name, description, icon, position, topic_kinds, post_role, docs_url, prefers_support) values
  ('announcements', 'Announcements', 'News from the KmerHosting team: new services, maintenance and changes.', 'Bullhorn', 10, '{announcement}', 'moderator', null, false),
  ('vps', 'VPS Hosting', 'LXC and KVM servers: installation, SSH, networking, performance and software.', 'VirtualMachine', 20, '{question,discussion}', 'member', 'https://kmerhosting.com/docs/services/lxc-vps', false),
  ('free-vps', 'Free VPS', 'Getting started with the Free VPS, its limits and what you can run on it.', 'Gift', 30, '{question,discussion}', 'member', 'https://kmerhosting.com/docs/services/free-vps', true),
  ('shared-hosting', 'Shared Hosting', 'Websites on cPanel and DirectAdmin: WordPress, PHP, files, SSL and reseller hosting.', 'Cloud', 40, '{question,discussion}', 'member', 'https://kmerhosting.com/docs/services/shared-hosting', false),
  ('domains-dns', 'Domains and DNS', 'Registering, transferring and pointing a domain, DNS records and nameservers.', 'Earth', 50, '{question,discussion}', 'member', 'https://kmerhosting.com/docs/services/domains', true),
  ('email', 'Email Hosting', 'Mailboxes, mail apps, webmail, SPF, DKIM and DMARC.', 'Email', 60, '{question,discussion}', 'member', 'https://kmerhosting.com/docs/services/email-hosting', false),
  ('databases', 'Databases', 'PostgreSQL, MariaDB, MongoDB, Redis and SQLite: connections, queries and backups.', 'DataBase', 70, '{question,discussion}', 'member', 'https://kmerhosting.com/docs/services/database-hosting', false),
  ('developers', 'Developers', 'Building with the KmerHosting developer platform.', 'Development', 80, '{question,discussion}', 'member', 'https://kmerhosting.com/docs/developer/overview', false),
  ('tutorials', 'Tutorials', 'Step by step guides written by the team and the community.', 'Education', 90, '{tutorial}', 'member', 'https://kmerhosting.com/docs', false),
  ('ideas', 'Ideas', 'Suggest an improvement and vote for the ones you want to see.', 'Idea', 100, '{idea}', 'member', 'https://kmerhosting.com/docs/platform/roadmap', false),
  ('off-topic', 'Off-topic', 'Introduce yourself, show a project or talk about anything else.', 'Chat', 110, '{discussion}', 'member', null, false)
on conflict (slug) do nothing;

insert into forum.categories (parent_id, slug, name, description, icon, position, topic_kinds, docs_url)
select p.id, c.slug, c.name, c.description, c.icon, c.position, '{question,discussion}', c.docs_url
from (values
  ('api', 'REST API', 'Requests, API keys, errors and rate limits of the REST API.', 'Api', 10, 'https://kmerhosting.com/docs/developer/rest-api'),
  ('sdk', 'SDK', 'The official SDKs: installation, types and examples.', 'Code', 20, 'https://kmerhosting.com/docs/developer/sdk'),
  ('cli', 'CLI', 'Managing services from the terminal with the command line tool.', 'Terminal', 30, 'https://kmerhosting.com/docs/developer/cli'),
  ('mcp', 'MCP server', 'Connecting AI assistants to KmerHosting with the MCP server.', 'Tools', 40, 'https://kmerhosting.com/docs/developer/mcp')
) c(slug, name, description, icon, position, docs_url)
join forum.categories p on p.slug = 'developers'
on conflict (slug) do nothing;

insert into forum.badges (slug, icon, tier, position) values
  ('first-topic', 'Forum', 'bronze', 10),
  ('first-reply', 'Reply', 'bronze', 20),
  ('first-solution', 'CheckmarkOutline', 'bronze', 30),
  ('one-year', 'Growth', 'bronze', 40),
  ('problem-solver', 'Star', 'silver', 50),
  ('well-liked', 'ThumbsUp', 'silver', 60),
  ('guide-writer', 'Education', 'silver', 70),
  ('bright-idea', 'Idea', 'silver', 80),
  ('expert', 'Trophy', 'gold', 90),
  ('trusted', 'Security', 'gold', 100)
on conflict (slug) do nothing;
