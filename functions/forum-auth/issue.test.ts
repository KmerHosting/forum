import { ForumAuthError, issue, type IssueDeps } from "./issue.ts";

const ID = "33333333-3333-4333-8333-333333333333";
const SESSION = "44444444-4444-4444-8444-444444444444";
const KEY = btoa("\x07".repeat(32));
const NOW = 1_800_000_000_000;
const STATE = "s".repeat(43);
const CHALLENGE = "c".repeat(43);

function equal(actual: unknown, expected: unknown, what = "") {
  const [a, b] = [JSON.stringify(actual), JSON.stringify(expected)];
  if (a !== b) throw new Error(`${what} expected ${b}, got ${a}`);
}
const request = (headers: Record<string, string> = {}) => new Request("https://x.supabase.co/functions/v1/forum-auth/issue", { method: "POST", headers: { authorization: "Bearer token", ...headers } });
const user = { id: ID, email: "someone@example.com", email_verified_at: "2026-01-01", __impersonation: null };
const deps = (change: Partial<IssueDeps> = {}): IssueDeps => ({
  requireUser: () => Promise.resolve(user),
  claims: () => Promise.resolve({ sub: ID, session_id: SESSION, aal: "aal2" }),
  key: KEY,
  forumOrigin: "https://forum.kmerhosting.com",
  now: () => NOW,
  ...change,
});
const body = { state: STATE, codeChallenge: CHALLENGE };

async function open(code: string) {
  const bytes = Uint8Array.from(atob(code.replace(/-/g, "+").replace(/_/g, "/")), (character) => character.charCodeAt(0));
  const key = await crypto.subtle.importKey("raw", new Uint8Array(32).fill(7), "AES-GCM", false, ["decrypt"]);
  const text = await crypto.subtle.decrypt({ name: "AES-GCM", iv: bytes.slice(0, 12), additionalData: new TextEncoder().encode("kmerhosting-forum-sign-in:v1") }, key, bytes.slice(12));
  return JSON.parse(new TextDecoder().decode(text));
}
async function refusal(call: Request, input: Record<string, unknown>, change: Partial<IssueDeps> = {}) {
  try {
    await issue(call, input, deps(change));
    return "issued";
  } catch (error) {
    if (error instanceof ForumAuthError) return error.code;
    throw error;
  }
}

Deno.test("the code says who and for how long, and nothing private", async () => {
  const { code, callbackUrl } = await issue(request(), body, deps());
  equal(callbackUrl, `https://forum.kmerhosting.com/auth/callback?code=${code}&state=${STATE}`);
  const { jti, ...claims } = await open(code);
  equal(claims, { v: 1, sub: ID, sid: SESSION, aal: "aal2", challenge: CHALLENGE, iat: NOW / 1000, exp: NOW / 1000 + 60 });
  const second = await open((await issue(request(), body, deps())).code);
  if (second.jti === jti) throw new Error("the same number twice");
});

Deno.test("nobody signs in as somebody else", async () => {
  let asked = 0;
  const requireUser = () => {
    asked += 1;
    return Promise.resolve(user);
  };
  for (const name of ["x-kmerhosting-impersonation", "x-kmerhosting-account", "x-kmerhosting-api-delegation"]) {
    equal(await refusal(request({ [name]: "1" }), body, { requireUser }), "own_account_required", name);
  }
  equal(asked, 0, "asked before refusing");
  equal(await refusal(request(), body, { requireUser: () => Promise.resolve({ ...user, __impersonation: { adminUserId: "a" } }) }), "own_account_required");
  equal(await refusal(request(), body, { requireUser: () => Promise.resolve({ ...user, __member: { id: ID } }) }), "own_account_required");
  equal(await refusal(request(), body, { claims: () => Promise.resolve({ sub: SESSION, session_id: SESSION }) }), "session_expired", "another person's token");
  equal(await refusal(request(), body, { claims: () => Promise.resolve(null) }), "session_expired");
  equal(await refusal(request(), body, { claims: () => Promise.resolve({ sub: ID }) }), "session_expired", "no session");
});

Deno.test("refuses an incomplete request, an unverified address and a missing key", async () => {
  for (const input of [{}, { state: STATE }, { state: `${STATE}&x=1`, codeChallenge: CHALLENGE }, { state: STATE, codeChallenge: "short" }, { state: [STATE], codeChallenge: CHALLENGE }]) {
    equal(await refusal(request(), input), "invalid_request", JSON.stringify(input));
  }
  equal(await refusal(request(), body, { requireUser: () => Promise.resolve({ ...user, email_verified_at: null }) }), "email_not_verified");
  equal(await refusal(request(), body, { key: "" }), "forum_unavailable");
  equal(await refusal(request(), body, { key: "not base64!" }), "forum_unavailable");
});
