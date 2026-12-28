// Calls that only the server of forum.kmerhosting.com makes: forum-media and forum-mail. Signed with
// FORUM_FUNCTION_SECRET (server/src/safety/signed.rs in KmerHosting/forum):
//
//   X-Forum-Timestamp   unix seconds, at most 2 minutes away
//   X-Forum-Request-Id  a fresh UUID, single use (claim_gateway_request, as for api.kmerhosting.com)
//   X-Forum-Signature   HMAC-SHA256 hex of timestamp.requestId.METHOD./function/path.contentType.sha256hex(body)

export class ForumCallError extends Error {
  constructor(public status: number, public code: string) {
    super(code);
  }
}

type Rpc = { rpc: (name: string, args: Record<string, unknown>) => PromiseLike<{ data: unknown; error: unknown }> };
export type ForumCall = { method: string; path: string; contentType: string; body: Uint8Array<ArrayBuffer> };

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const MAX_AGE_SECONDS = 120;
const encoder = new TextEncoder();

const hex = (bytes: ArrayBuffer) => Array.from(new Uint8Array(bytes), (byte) => byte.toString(16).padStart(2, "0")).join("");

export async function forumSignature(secret: string, timestamp: string, requestId: string, call: ForumCall) {
  const text = [timestamp, requestId, call.method, call.path, call.contentType, hex(await crypto.subtle.digest("SHA-256", call.body))].join(".");
  const key = await crypto.subtle.importKey("raw", encoder.encode(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return hex(await crypto.subtle.sign("HMAC", key, encoder.encode(text)));
}

function same(a: string, b: string) {
  if (a.length !== b.length) return false;
  let difference = 0;
  for (let index = 0; index < a.length; index += 1) difference |= a.charCodeAt(index) ^ b.charCodeAt(index);
  return difference === 0;
}

/** The path as the server signed it: "/forum-media/<uuid>/640.webp", without the platform's prefix. */
export const forumPath = (request: Request) => new URL(request.url).pathname.replace(/^\/functions\/v1(?=\/)/, "");

/** The body, with an end at `maxBytes`: a larger one is refused before it is all read. */
async function readBody(request: Request, maxBytes: number) {
  if (Number(request.headers.get("content-length") || 0) > maxBytes) throw new ForumCallError(413, "too_large");
  const chunks: Uint8Array[] = [];
  let size = 0;
  for await (const chunk of request.body ?? []) {
    size += chunk.byteLength;
    if (size > maxBytes) throw new ForumCallError(413, "too_large");
    chunks.push(chunk);
  }
  const body = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) {
    body.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return body;
}

/** The call, once its signature, its age and its single use are checked. Throws a ForumCallError. */
export async function verifyForumCall(db: unknown, request: Request, maxBytes: number, options: { secret?: string; now?: number } = {}): Promise<ForumCall> {
  const header = (name: string) => (request.headers.get(name) || "").trim();
  const secret = options.secret ?? Deno.env.get("FORUM_FUNCTION_SECRET") ?? "";
  if (secret.length < 32) throw new ForumCallError(503, "not_configured");
  const timestamp = header("x-forum-timestamp");
  const requestId = header("x-forum-request-id");
  const signature = header("x-forum-signature");
  if (!/^\d{10}$/.test(timestamp) || !UUID_RE.test(requestId) || !/^[0-9a-f]{64}$/.test(signature)) throw new ForumCallError(401, "unauthorized");
  const now = (options.now ?? Date.now()) / 1000;
  if (Math.abs(now - Number(timestamp)) > MAX_AGE_SECONDS) throw new ForumCallError(401, "unauthorized");
  const call = { method: request.method, path: forumPath(request), contentType: header("content-type"), body: await readBody(request, maxBytes) };
  if (!same(await forumSignature(secret, timestamp, requestId, call), signature)) throw new ForumCallError(401, "unauthorized");
  const { data, error } = await (db as Rpc).rpc("claim_gateway_request", { p_request_id: requestId });
  if (error) throw new ForumCallError(503, "unavailable");
  if (data !== true) throw new ForumCallError(401, "unauthorized");
  return call;
}
