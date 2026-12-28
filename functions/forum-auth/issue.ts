// The sign-in code of forum.kmerhosting.com: who signed in on the dashboard, sealed so that only the
// forum's server can read it. It has no e-mail address and no Supabase token, lives 60 seconds, works
// once, and only in the browser that started the sign-in (PKCE S256).

export class ForumAuthError extends Error {
  constructor(public status: number, public code: string, message: string) {
    super(message);
  }
}

type Json = Record<string, unknown>;
export type IssueDeps = {
  /** requireSupabaseUser of _shared, unchanged. */
  requireUser: (request: Request) => Promise<Json>;
  /** Claims of the person's access token, once its signature is checked. */
  claims: (token: string) => Promise<Json | null>;
  /** FORUM_AUTH_KEY: 32 bytes in base64, the same as on the forum's server. */
  key: string;
  forumOrigin: string;
  now?: () => number;
};

// The forum's server opens nothing sealed for another purpose (server/src/auth/code.rs).
const PURPOSE = new TextEncoder().encode("kmerhosting-forum-sign-in:v1");
const LIFE_SECONDS = 60;
const SECRET_RE = /^[A-Za-z0-9_-]{43}$/;
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

// Somebody else's account, whatever the way: an administrator's customer view, a member of an account,
// a call made for the owner of an API key. Nobody signs in to the forum as another person.
const OTHER_ACCOUNT_HEADERS = [
  "x-kmerhosting-impersonation",
  "x-kmerhosting-account",
  "x-kmerhosting-api-delegation",
  "x-kmerhosting-gateway-user-id",
];

const base64Url = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");

async function seal(key: string, claims: Json) {
  let bytes: Uint8Array<ArrayBuffer>;
  try {
    bytes = Uint8Array.from(atob(key.trim()), (character) => character.charCodeAt(0));
  } catch {
    bytes = new Uint8Array();
  }
  if (bytes.length !== 32) {
    console.error("forum-auth: FORUM_AUTH_KEY must be 32 bytes in base64");
    throw new ForumAuthError(503, "forum_unavailable", "The community is not available right now. Please try again later.");
  }
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const aes = await crypto.subtle.importKey("raw", bytes, "AES-GCM", false, ["encrypt"]);
  const sealed = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: PURPOSE }, aes, new TextEncoder().encode(JSON.stringify(claims))));
  const all = new Uint8Array(iv.length + sealed.length);
  all.set(iv);
  all.set(sealed, iv.length);
  return base64Url(all);
}

/** POST /issue {state, codeChallenge}: the code, and the only address it may be taken to. */
export async function issue(request: Request, body: Json, deps: IssueDeps) {
  const refuse = () => new ForumAuthError(403, "own_account_required", "Sign in with your own KmerHosting account to open the community.");
  if (OTHER_ACCOUNT_HEADERS.some((name) => request.headers.has(name))) throw refuse();
  const state = typeof body.state === "string" ? body.state : "";
  const challenge = typeof body.codeChallenge === "string" ? body.codeChallenge : "";
  if (!SECRET_RE.test(state) || !SECRET_RE.test(challenge)) {
    throw new ForumAuthError(400, "invalid_request", "This sign-in link is not complete. Start again from the community.");
  }
  const user = await deps.requireUser(request);
  if (user.__impersonation || user.__member) throw refuse();

  const token = (request.headers.get("authorization") || "").match(/^Bearer\s+(\S+)$/i)?.[1] || "";
  const claims = token ? await deps.claims(token) : null;
  const accountId = String(user.id || "");
  const sessionId = typeof claims?.session_id === "string" ? claims.session_id : "";
  if (!UUID_RE.test(accountId) || claims?.sub !== accountId || !UUID_RE.test(sessionId)) {
    throw new ForumAuthError(401, "session_expired", "Your session has expired. Please sign in again.");
  }
  if (!user.email_verified_at) {
    throw new ForumAuthError(403, "email_not_verified", "Verify your email address before you open the community.");
  }
  const now = Math.floor((deps.now ?? Date.now)() / 1000);
  const code = await seal(deps.key, {
    v: 1,
    jti: crypto.randomUUID(),
    sub: accountId,
    sid: sessionId,
    aal: claims.aal === "aal2" ? "aal2" : "aal1",
    challenge,
    iat: now,
    exp: now + LIFE_SECONDS,
  });
  return { code, callbackUrl: `${deps.forumOrigin}/auth/callback?code=${code}&state=${state}` };
}
